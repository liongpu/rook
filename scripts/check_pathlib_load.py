#!/usr/bin/env python3
"""Check pinned pathlib geometry and page completion under bounded local CPU load.

Use --assets for a preverified directory or --fetch for opt-in HTTPS downloads
into temporary space. The replay broker grants just the loopback fixture origin.
"""
import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
import time
from urllib.parse import urlsplit

sys.dont_write_bytecode = True
from mcp_client import McpClient
from tree_cpu import collect, delta

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / 'benchmarks/pathlib-replay.json'
HEIGHT = b"""
function measure(){
 const start=performance.now();
 const height=document.body.scrollHeight;
 console.log(JSON.stringify([height, performance.now()-start,document.querySelectorAll('.copybutton').length]));
}
measure();window.addEventListener('load',measure);
"""
GEOMETRY = b"""<script>const start=performance.now();try{const value=document.body.scrollHeight;console.log('height='+value)}catch(e){console.log(e.name+': '+e.message)}finally{console.log('layout ms='+(performance.now()-start))}</script>"""
ORDER = ('two', 'analytics', 'geometry', 'two')


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def load_assets(directory, fetch):
    data = {}
    pins = json.loads(MANIFEST.read_text())
    for name, item in pins.items():
        require(name == Path(name).name and name not in ('.', '..'), 'Bad asset name')
        path = directory / name
        if fetch:
            url = urlsplit(item['url'])
            require(url.scheme == 'https' and url.netloc in ('analytics.python.org', 'docs.python.org'),
                    'Unexpected fixture origin')
            subprocess.run(['curl', '-q', '--fail', '--silent', '--show-error', '--compressed',
                            '--max-time', '20', '--max-filesize', '1048576', '--output', str(path),
                            item['url']], check=True, timeout=25)
        require(path.stat().st_size == item['bytes'], f'Fixture size drift in {name}')
        body = path.read_bytes()
        require(sha256(body).hexdigest() == item['sha256'], f'Fixture hash drift in {name}')
        data[name] = body
    html = data.pop('pathlib.html')
    script = pins['analytics.js']['url'].encode()
    require(html.count(script) == 1, 'Expected one deferred analytics tag')
    data['height.js'] = HEIGHT
    data['two.html'] = html.replace(script, b'/height.js')
    data['analytics.html'] = html.replace(script, b'/analytics.js')
    at = html.index(script)
    data['geometry.html'] = html[:html.rindex(b'<script', 0, at)] + html[html.index(b'</script>', at)+9:] + GEOMETRY
    return data


@contextmanager
def fixture(data):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            requests.append(self.path)
            self.send_response(204)
            self.end_headers()

        def do_GET(self):
            name = urlsplit(self.path).path.rsplit('/', 1)[-1]
            requests.append(self.path)
            if name not in data:
                self.send_error(404)
                return
            body = data[name]
            mime = {'.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript'}[Path(name).suffix]
            self.send_response(200)
            self.send_header('Content-Type', mime + '; charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as server:
        thread = Thread(target=server.serve_forever, args=(0.05,), daemon=True)
        thread.start()
        try:
            yield 'http://127.0.0.1:' + str(server.server_port), requests
        finally:
            server.shutdown()
            thread.join()


@contextmanager
def pressure(count):
    jobs = []
    try:
        for _ in range(count):
            # Bound each helper independently, including if the harness exits.
            jobs.append(subprocess.Popen([sys.executable, '-c',
                'import time\nend=time.monotonic()+60\nwhile time.monotonic()<end: sum(range(3000))']))
        if jobs:
            time.sleep(0.7)
        yield jobs
    finally:
        for job in jobs:
            if job.poll() is None:
                job.terminate()
        for job in jobs:
            job.wait(timeout=5)


def deadline_counts(rows):
    """Navigation and its follow-up assertion are separate worker commands."""
    counts = {'navigate': 0, 'verify': 0}
    for row in rows:
        if row.get('error') == 'execution deadline exceeded':
            counts['navigate'] += 1
        elif row.get('verification_error') == 'execution deadline exceeded':
            counts['verify'] += 1
    return counts


def run_one(client, origin, requests, variant, row):
    def call(name, **args):
        result = client.call('tools/call', {'name': 'rook_' + name, 'arguments': args})['result']
        return json.loads(result['content'][0]['text'])

    sid = call('session_create', capture_snapshot=False)['session']
    try:
        requests.clear()
        before = collect(client.proc.pid)
        start = time.monotonic_ns()
        response = call('navigate', session=sid, url=f'{origin}/library/{variant}.html', capture_snapshot=False)
        row['wall_ms'] = (time.monotonic_ns() - start) / 1e6
        row['tree_cpu_ms'] = delta(before, collect(client.proc.pid))
        page = response.get('page', {})
        row.update({k: page.get(k) for k in ('http_status', 'document_complete', 'realm_valid',
                                              'execution_us', 'dom_revision', 'error', 'console', 'warnings')})
        row['requests'] = requests[:]
        if not (page.get('ok') and page.get('http_status') == 200 and page.get('realm_valid')
                and page.get('document_complete') and not page.get('error')):
            return
        verify_start = time.monotonic_ns()
        actual = call('evaluate', session=sid, capture_snapshot=False,
                      source='JSON.stringify([!!document.getElementById("pathlib.Path"), document.querySelectorAll(".copybutton").length])')
        row['verification_wall_ms'] = (time.monotonic_ns() - verify_start) / 1e6
        evaluated = actual.get('page') or {}
        row['verification_execution_us'] = evaluated.get('execution_us')
        row['verification_broker_retired'] = (
            'broker execution watchdog retired worker' in (evaluated.get('warnings') or []))
        result = evaluated.get('result')
        if not evaluated.get('ok') or not isinstance(result, str):
            row['verification_error'] = (evaluated.get('error') or actual.get('error')
                                         or 'missing geometry verification result')
            return
        try:
            row['state'] = json.loads(result)
        except json.JSONDecodeError:
            row['verification_error'] = 'invalid geometry verification result'
            return
        names = {Path(urlsplit(path).path).name for path in requests}
        ok = row['state'] == [True, 83] and {'pydoctheme.css', 'basic.css', 'copybutton.js'} <= names
        if variant == 'two':
            ok = ok and 'height.js' in names and [json.loads(line)[::2] for line in row['console']] == [[35693, 0], [35693, 83]]
        elif variant == 'geometry':
            ok = ok and 'height=35693' in row['console']
        else:
            ok = ok and 'analytics.js' in names
        row['ok'] = ok
    finally:
        call('session_close', session=sid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    src = parser.add_mutually_exclusive_group(required=True)
    src.add_argument('--assets', type=Path)
    src.add_argument('--fetch', action='store_true')
    parser.add_argument('--load', type=int, default=0, help='CPU-bound helpers, opt-in only')
    parser.add_argument('--batches', type=int, default=17)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    require(0 <= args.load <= min(32, os.cpu_count() or 1) and 1 <= args.batches <= 17, 'Invalid load or batch count')
    binary = args.binary.resolve()
    files = (binary, binary.with_name('rook-worker'), MANIFEST, Path(__file__),
             ROOT/'scripts/tree_cpu.py', ROOT/'scripts/mcp_client.py')

    def pins():
        return {p.name: sha256(p.read_bytes()).hexdigest() for p in files}

    with TemporaryDirectory() as temp:
        data = load_assets(args.assets or Path(temp), args.fetch)
    report = dict(created_utc=datetime.now(timezone.utc).isoformat(), pins=pins(),
                  load=args.load, host_cpus=os.cpu_count(), rows=[], load_cpu_cores=[], exits=[],
                  served_sha256={k: sha256(v).hexdigest() for k, v in data.items()},
                  scope='Loopback replay. Tree CPU and wall cover navigation. execution_us can be only the final worker segment.')
    try:
        with pressure(args.load) as jobs:
            for index in range(args.batches):
                start = time.monotonic()
                before = [collect(job.pid) for job in jobs]
                with fixture(data) as (origin, requests):
                    client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
                    try:
                        client.initialize()
                        for variant in ORDER:
                            row = dict(variant=variant, batch=index, ok=False)
                            report['rows'].append(row)
                            run_one(client, origin, requests, variant, row)
                    finally:
                        client.close()
                        report['exits'].append(client.proc.returncode)
                cpu = sum(delta(a, collect(p.pid)) for a, p in zip(before, jobs))
                report['load_cpu_cores'].append(cpu / 1000 / (time.monotonic() - start))
    finally:
        report['inputs_unchanged'] = report['pins'] == pins()
        report['passed'] = sum(r['ok'] for r in report['rows'])
        report['deadline_by_stage'] = deadline_counts(report['rows'])
        report['deadline_errors'] = sum(report['deadline_by_stage'].values())
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
        print(report['passed'], 'passed,', report['deadline_errors'], 'deadline errors', flush=True)
    require(report['passed'] == len(ORDER) * args.batches and report['inputs_unchanged']
            and report['exits'] == [0] * args.batches, 'Replay incomplete or failed')


if __name__ == '__main__':
    main()
