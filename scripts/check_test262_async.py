#!/usr/bin/env python3
"""Run pinned positive Test262 async scripts in fresh browser documents."""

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

import yaml

from reference_browser import ReferenceBrowser
from reference_inputs import inputs

REVISION = '2d7b22ad527737bf5017469aacffb5fa7ba19c60'
ARCHIVE_SHA256 = '0241f5d7012cf75a6d0491f1d0992d678da3406c0d32d1a96df844ef2de59ab4'
FOLDERS = (
    'test/built-ins/Promise/',
    'test/language/expressions/async-function/',
    'test/language/statements/async-function/',
    'test/language/expressions/async-arrow-function/',
)
ENGINES = ('rook', 'chrome', 'firefox')
DONE = 'Test262:AsyncTestComplete'
CONTROLS = {
    'passed': 'Promise.resolve().then(() => $DONE());',
    'failed': 'Promise.resolve().then(() => $DONE(new Error("fixture failure")));',
    'missing_completion': 'Promise.resolve("fixture without completion");',
    'duplicate': 'Promise.resolve().then(() => { $DONE(); $DONE(); });',
    'uncaught': '$DONE(); throw new Error("fixture uncaught failure");',
    'utf8': 'const value = {\u00a0get item() {return 42;} }; $DONE(value.item === 42 ? undefined : "wrong value");',
    'inherited_array_setter': (
        'Object.defineProperty(Array.prototype, 0, {set() {throw Error("fixture setter");}});'
        'Promise.resolve().then(() => $DONE());'
    ),
    'timer': 'setTimeout(() => Promise.resolve().then(() => $DONE()), 45);',
}
SUPPORT = b"""
(() => {
  const output = { completion: [], errors: [] };
  const define = Object.defineProperty;
  Object.defineProperty(globalThis, '__rookTest262AsyncResult', { value: output });
  Object.defineProperty(globalThis, 'print', {
    writable: true, configurable: true,
    value(value) {
      const text = String(value);
      if (text.startsWith('Test262:AsyncTest') && output.completion.length < 2) {
        define(output.completion, output.completion.length, { value: text.slice(0, 500), enumerable: true });
      }
    }
  });
  addEventListener('error', event => {
    if (output.errors.length < 4) {
      define(output.errors, output.errors.length, { value: String(event.message || 'script error'), enumerable: true });
    }
  });
})();
"""
PAGE = b'<!doctype html><title>Test262</title><script src="support.js"></script>' \
       b'<script src="harness.js"></script><script src="case.js"></script>'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def load_suite(archive):
    if digest(archive) != ARCHIVE_SHA256:
        raise ValueError('Unexpected Test262 archive digest')
    prefix = f'test262-{REVISION}/'
    files = {}
    with tarfile.open(archive, 'r|gz') as tar:
        for member in tar:
            path = member.name.removeprefix(prefix)
            if not (member.isfile() and member.name.startswith(prefix) and path.endswith('.js')
                    and path.startswith(('harness/', *FOLDERS))):
                continue
            if member.size > 2_000_000 or path in files:
                raise ValueError(f'Unexpected Test262 archive member {path}')
            with tar.extractfile(member) as stream:
                files[path] = stream.read().decode('utf-8')

    def harness(includes=()):
        names = ['assert.js', 'sta.js', 'doneprintHandle.js', *includes]
        return '\n;\n'.join(files[f'harness/{name}'] for name in dict.fromkeys(names)).encode()

    tests = [(f'control:{name}', 'sloppy', harness(), case.encode(),
              name if name in ('failed', 'missing_completion', 'duplicate', 'uncaught') else 'passed', 'control')
             for name, case in CONTROLS.items()]
    skipped = Counter()
    for path, source in sorted(files.items()):
        if not path.startswith(FOLDERS):
            continue
        frontmatter = re.search(r'/\*---(.*?)---\*/', source, re.S)
        if frontmatter is None:
            skipped['no test metadata'] += 1
            continue
        metadata = yaml.safe_load(frontmatter[1])
        flags = set(metadata.get('flags', []))
        if 'async' not in flags:
            skipped['non-async test'] += 1
            continue
        if flags - {'async', 'onlyStrict', 'noStrict'} or 'negative' in metadata or '$262' in source:
            skipped['other execution mode, expected failure, or host dependency'] += 1
            continue
        setup = harness(metadata.get('includes', []))
        group = 'await-dictionary' if 'await-dictionary' in metadata.get('features', []) else 'standard'
        for mode in ('sloppy', 'strict'):
            if (mode == 'sloppy' and 'onlyStrict' in flags) or (mode == 'strict' and 'noStrict' in flags):
                continue
            script = ('"use strict";\n' + source if mode == 'strict' else source).encode()
            tests.append((path, mode, setup, script, 'passed', group))
    if len(tests) == len(CONTROLS):
        raise RuntimeError('No eligible Test262 async scripts')
    return tests, skipped


@contextmanager
def fixture_origin(tests):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            route = re.fullmatch(r'/([0-9]+)/(index.html|support.js|harness.js|case.js)', self.path)
            if route is None or int(route[1]) >= len(tests):
                self.send_error(404)
                return
            _, _, harness, source, _, _ = tests[int(route[1])]
            name = route[2]
            data = {'index.html': PAGE, 'support.js': SUPPORT, 'harness.js': harness, 'case.js': source}[name]
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8' if name == 'index.html'
                             else 'text/javascript; charset=utf-8')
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


def run_test(browser, url):
    response = browser.navigate(url)
    warnings = []
    if browser.engine == 'rook':
        page = response['page']
        if not (page['realm_valid'] and page['document_complete'] and page['http_status'] == 200):
            raise RuntimeError('Incomplete Rook test document')
        warnings = [w for w in page['warnings'] if 'script' in w.lower()]
    deadline = time.monotonic() + 1.5
    while True:
        result = json.loads(browser.evaluate('JSON.stringify(globalThis.__rookTest262AsyncResult ?? null)'))
        if result is None:
            return 'harness_missing', {'warnings': warnings}
        completion = result['completion']
        if result['errors'] or warnings:
            return 'uncaught', {**result, 'warnings': warnings}
        if len(completion) > 1:
            return 'duplicate', result
        if completion:
            if completion == [DONE]:
                return 'passed', result
            return 'failed', result
        if time.monotonic() >= deadline:
            return 'missing_completion', result
        time.sleep(0.01)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--archive', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--engine', choices=(*ENGINES, 'all'), default='all')
    args = parser.parse_args()
    tests, skipped = load_suite(args.archive)
    pins = inputs(args.rook)
    report = {
        'scope': 'Pinned positive asynchronous classic Script cases in fresh documents served over owned HTTP.',
        'revision': REVISION, 'archive_sha256': ARCHIVE_SHA256, 'folders': FOLDERS,
        'exclusions': skipped, 'inputs': pins, 'driver_sha256': digest(Path(__file__)),
        'rows': [], 'browsers': {}, 'feature_detection': {}, 'cleanup': {}, 'fatal_errors': {},
    }
    engines = ENGINES if args.engine == 'all' else (args.engine,)
    with fixture_origin(tests) as origin:
        for engine in engines:
            browser = None
            try:
                browser = ReferenceBrowser(engine, args.rook, origin, capture_snapshot=False)
                if engine == 'chrome':
                    browser.client.track_metrics = False
                report['browsers'][engine] = browser.metadata if engine != 'rook' else browser.metadata['initialize']['serverInfo']
                for index, (path, mode, _, code, expected, group) in enumerate(tests):
                    try:
                        observed, details = run_test(browser, f'{origin}/{index}/index.html')
                    except Exception as error:
                        observed, details = 'driver_error', {'error': str(error)[:600]}
                    if index == 0 and observed == 'passed':
                        report['feature_detection'][engine] = json.loads(browser.evaluate(
                            'JSON.stringify([typeof Promise.allKeyed, typeof Promise.allSettledKeyed])'))
                    row = dict(engine=engine, path=path, mode=mode, expected=expected, observed=observed, group=group,
                               source_sha256=hashlib.sha256(code).hexdigest(), correct=expected == observed)
                    report['rows'].append(row)
                    if not row['correct']:
                        row['details'] = details
                        if group != 'await-dictionary' or observed == 'driver_error':
                            print(f'{engine}: {path} ({mode}): {observed}', flush=True)
                        if group == 'control':
                            raise RuntimeError('The async test oracle did not classify a control correctly')
                    if (index + 1) % 100 == 0:
                        print(f'{engine}: {index + 1}/{len(tests)}', flush=True)
            except Exception as error:
                report['fatal_errors'][engine] = repr(error)
            finally:
                if browser is not None:
                    report['cleanup'][engine] = browser.close()
    report['inputs_unchanged'] = pins == inputs(args.rook) and digest(args.archive) == ARCHIVE_SHA256
    report['test_variants'] = Counter(test[-1] for test in tests)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    for engine in engines:
        for group in ('control', 'standard', 'await-dictionary'):
            rows = [row for row in report['rows'] if row['engine'] == engine and row['group'] == group]
            print(engine, group, sum(row['correct'] for row in rows), len(rows), flush=True)
    return not (report['inputs_unchanged'] and not report['fatal_errors']
                and all(item['clean_exit'] for item in report['cleanup'].values())
                and len(report['rows']) == len(tests) * len(engines)
                and all(row['correct'] or (row['group'] == 'await-dictionary' and row['observed'] != 'driver_error')
                        for row in report['rows']))


if __name__ == '__main__':
    raise SystemExit(main())
