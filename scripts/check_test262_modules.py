#!/usr/bin/env python3
"""Run pinned Test262 ECMAScript module tests through browser module loading."""

import argparse
from collections import Counter
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import tarfile
from threading import Thread
import time
from urllib.parse import unquote, urlsplit

import yaml

from check_test262_async import ARCHIVE_SHA256, DONE, ENGINES, REVISION, SUPPORT, digest
from reference_browser import ReferenceBrowser
from reference_inputs import inputs

FOLDER = 'test/language/module-code/'
PROPOSALS = frozenset(('source-phase-imports', 'source-phase-imports-module-source', 'import-defer'))
CONTROLS = {
    'suspended_then_fulfilled': ('await new Promise(resolve => setTimeout(resolve, 75));', 'fulfilled'),
    'runtime_rejection': ('await Promise.reject(new RangeError("control"));', 'RangeError'),
    'custom_rejection': ('throw new Test262Error("control");', 'Test262Error'),
    'parse_rejection': ('export const;', 'SyntaxError'),
    'link_rejection': ('import { missing } from "./control_fixture.js";', 'SyntaxError'),
    'async_signal': ('await Promise.resolve(); $DONE();', 'fulfilled'),
    'missing_signal': ('await Promise.resolve();', 'missing_completion'),
}


def load_suite(archive):
    if digest(archive) != ARCHIVE_SHA256:
        raise ValueError('Unexpected Test262 archive digest')
    prefix = f'test262-{REVISION}/'
    files = {}
    with tarfile.open(archive, 'r|gz') as tar:
        for member in tar:
            path = member.name.removeprefix(prefix)
            if not (member.isfile() and member.name.startswith(prefix)
                    and path.startswith(('harness/', FOLDER)) and path.endswith(('.js', '.json'))):
                continue
            if member.size > 2_000_000 or path in files:
                raise ValueError(f'Unexpected Test262 archive member {path}')
            with tar.extractfile(member) as stream:
                files[path] = stream.read()

    def harness(includes=()):
        names = ('assert.js', 'sta.js', 'doneprintHandle.js', *includes)
        return b'\n;\n'.join(files[f'harness/{name}'] for name in dict.fromkeys(names))

    tests = []
    for name, (code, expected) in CONTROLS.items():
        path = f'control/{name}.js'
        files[path] = code.encode()
        tests.append(dict(path=path, expected=expected, setup=harness(), group='control',
                          asynchronous=name in ('async_signal', 'missing_signal'), phase=None))
    files['control/control_fixture.js'] = b'export const other = 1;'

    excluded = Counter()
    for path, body in sorted(files.items()):
        if not path.startswith(FOLDER) or not path.endswith('.js'):
            continue
        text = body.decode('utf-8')
        metadata_text = re.search(r'/\*---(.*?)---\*/', text, re.S)
        if metadata_text is None:
            excluded['fixture or no metadata'] += 1
            continue
        meta = yaml.safe_load(metadata_text[1])
        flags = set(meta.get('flags', []))
        if 'module' not in flags or flags - {'module', 'async', 'generated'}:
            excluded['other execution mode'] += 1
            continue
        if '$262' in text:
            excluded['Test262 host dependency'] += 1
            continue
        features = set(meta.get('features', []))
        if features & PROPOSALS:
            excluded['unratified import proposals'] += 1
            continue
        negative = meta.get('negative', {})
        tests.append(dict(path=path, expected=negative.get('type', 'fulfilled'),
                          setup=harness(meta.get('includes', [])), group='test262',
                          asynchronous='async' in flags, phase=negative.get('phase'),
                          top_level_await='top-level-await' in features or '/top-level-await/' in path))
    if len(tests) == len(CONTROLS):
        raise RuntimeError('No eligible Test262 module tests')
    return tests, files, excluded


@contextmanager
def origin_server(tests, files):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            route = re.fullmatch(r'/([0-9]+)/(.*)', unquote(urlsplit(self.path).path))
            if route is None or int(route[1]) >= len(tests):
                self.send_error(404)
                return
            test = tests[int(route[1])]
            name = route[2]
            mime = 'text/javascript'
            if name == 'index.html':
                mime = 'text/html'
                data = (b'<!doctype html><title>Test262 modules</title><script src="support.js"></script>'
                        b'<script src="harness.js"></script><script src="start.js"></script>')
            elif name == 'support.js':
                data = SUPPORT
            elif name == 'harness.js':
                data = test['setup']
            elif name == 'start.js':
                data = (
                    'globalThis.__test262Module = ["pending"];\n'
                    f'import({json.dumps("./" + test["path"])}).then('
                    '() => {globalThis.__test262Module = ["fulfilled"];},'
                    'error => {globalThis.__test262Module = ["rejected", error?.constructor?.name ?? typeof error];});'
                ).encode()
            else:
                data = files.get(name)
                if name.endswith('.json'):
                    mime = 'application/json'
            if data is None:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header('Content-Type', mime+'; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f'http://127.0.0.1:{server.server_port}'
        finally:
            server.shutdown()
            thread.join()


def observe(browser, path, asynchronous):
    response = browser.navigate(path)
    if browser.engine == 'rook':
        page = response['page']
        if not (page['realm_valid'] and page['document_complete'] and page['http_status'] == 200):
            raise RuntimeError('Incomplete Rook test document')
    deadline = time.monotonic() + 1.5
    while True:
        details = json.loads(browser.evaluate(
            'JSON.stringify([globalThis.__test262Module??null, globalThis.__rookTest262AsyncResult??null])'))
        result, test = details
        if result is None or test is None:
            return 'harness_missing', details
        state = result[0]
        completion = test['completion']
        if test['errors']:
            return 'uncaught', details
        if state == 'rejected':
            return result[1], details
        if len(completion) > 1:
            return 'duplicate', details
        if completion and completion != [DONE]:
            return 'failed', details
        if state == 'fulfilled' and (not asynchronous or completion == [DONE]):
            return 'fulfilled', details
        if time.monotonic() > deadline:
            return 'missing_completion' if state == 'fulfilled' else state, details
        time.sleep(0.01)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--archive', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--engine', choices=(*ENGINES, 'all'), default='all')
    args = parser.parse_args()
    tests, files, exclusions = load_suite(args.archive)
    before = inputs(args.rook)
    results, fatal, cleanup = [], {}, {}
    engines = ENGINES if args.engine == 'all' else (args.engine,)
    with origin_server(tests, files) as origin:
        for engine in engines:
            browser = None
            try:
                browser = ReferenceBrowser(engine, args.rook, origin, capture_snapshot=False)
                if engine == 'chrome':
                    browser.client.track_metrics = False
                for index, test in enumerate(tests):
                    path = test['path']
                    try:
                        observed, details = observe(browser, f'{origin}/{index}/index.html', test['asynchronous'])
                    except Exception as error:
                        observed, details = 'driver_error', str(error)[:600]
                    row = {key: value for key, value in test.items() if key != 'setup'}
                    row.update(engine=engine, observed=observed, correct=observed == test['expected'],
                               source_sha256=hashlib.sha256(files[path]).hexdigest())
                    results.append(row)
                    if not row['correct']:
                        row['details'] = details
                        print(f'{engine}: {path}: expected {test["expected"]}, saw {observed}', flush=True)
                        if test['group'] == 'control':
                            raise RuntimeError('Module test oracle failed a control')
                    if (index + 1) % 100 == 0:
                        print(f'{engine}: {index + 1}/{len(tests)}', flush=True)
            except Exception as error:
                fatal[engine] = repr(error)
            finally:
                if browser is not None:
                    cleanup[engine] = browser.close()

    unchanged = inputs(args.rook) == before and digest(args.archive) == ARCHIVE_SHA256
    report = dict(scope='Pinned Test262 module tests imported over owned HTTP in fresh documents. '
                        'Negative results compare exception types exposed by the browser import promise; '
                        'parse and link phases are recorded from metadata.',
                  revision=REVISION, archive_sha256=ARCHIVE_SHA256, folder=FOLDER, excluded=exclusions,
                  inputs=before, inputs_unchanged=unchanged, driver_sha256=digest(Path(__file__)),
                  results=results, fatal=fatal, cleanup=cleanup)
    args.output.write_text(json.dumps(report, indent=2)+'\n')
    for engine in engines:
        rows = [row for row in results if row['engine'] == engine]
        print(engine, sum(row['correct'] for row in rows), len(rows), fatal.get(engine, ''), flush=True)
    return not (unchanged and not fatal and len(results) == len(tests) * len(engines)
                and all(value['clean_exit'] for value in cleanup.values())
                and all(row['correct'] for row in results))


if __name__ == '__main__':
    raise SystemExit(main())
