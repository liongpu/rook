#!/usr/bin/env python3
"""Compare cold public CLI navigation at four equal HTML sizes."""
import argparse
from datetime import datetime, timezone
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import statistics
import sys
import threading

sys.dont_write_bytecode = True
from benchmark_browsers import measure, percentile, probe_memory_sampler
from checkpoint import frozen

ROOT = Path(__file__).resolve().parents[1]
EXPRESSION = 'JSON.stringify([document.title,document.querySelector("#out").textContent,globalThis.counter])'
EXPECTED = ['Ingress', 'Đích 🦀', 1]
HEAD = '<!doctype html><meta charset=utf-8><title>Ingress</title><!--'.encode()
TAIL = '--><p id=out>Đích 🦀</p><script>globalThis.counter=(globalThis.counter||0)+1</script>'.encode()
BODIES = {f'/{kib}': HEAD + b'"' * (kib * 1024 - len(HEAD) - len(TAIL)) + TAIL
          for kib in (64, 256, 512, 1024)}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(engine, binary, origin, path):
    if engine == 'obscura':
        return [str(binary), 'fetch', origin + path, '--allow-private-network', '--wait', '0',
                '--eval', EXPRESSION, '--quiet']
    return [str(binary), 'open', origin + path, '--allow-loopback-origin', origin,
            '--eval', EXPRESSION, '--result-only', '--json']


def observe(row, engine):
    try:
        payload = json.loads(row['stdout'])
        if engine == 'obscura':
            actual = payload
        else:
            if not payload['ok']:
                raise ValueError(payload['error'])
            actual = json.loads(payload['result'])
        return {'correct': row['exit_code'] == 0 and actual == EXPECTED, 'actual': actual}
    except (ValueError, KeyError, TypeError) as error:
        return {'correct': False, 'error': str(error)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--obscura', type=Path, default=ROOT/'target/obscura-baseline/obscura')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binaries = {'rook': args.rook.resolve(), 'previous_rook': args.baseline.resolve(), 'obscura': args.obscura.resolve()}

    def pins():
        engines = {engine: {p.name: digest(p) for p in ([path] if engine == 'obscura'
                            else [path, path.with_name('rook-worker')])}
                   for engine, path in binaries.items()}
        return {'binaries': engines, 'sources': frozen()}

    before = pins()
    assert before['binaries']['obscura']['obscura'] == 'f38b86b84c97e679f20ef814eeb26198bfbd6451fe7a7fcadf4c3049395b012f'
    sampler = probe_memory_sampler()
    assert sampler['verified']

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            body = BODIES.get(self.path)
            if body is None:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header('Content-Type', 'text/html;charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    origin = 'http://127.0.0.1:' + str(server.server_port)
    commands = {path: {e: command(e,b,origin,path) for e,b in binaries.items()} for path in BODIES}
    samples, preflight = [], []
    try:
        for path, group in commands.items():
            order = list(group)
            for engine in order:
                sample = measure(group[engine])
                preflight.append({**sample, **observe(sample, engine), 'engine': engine, 'bytes': len(BODIES[path])})
            for trial in range(35):
                order = order[1:] + order[:1]
                for engine in order:
                    row = measure(group[engine], memory=trial >= 30,
                                  expected_processes=1 if engine == 'obscura' else 2)
                    samples.append({**row, **observe(row, engine), 'engine': engine, 'trial': trial,
                                    'bytes': len(BODIES[path])})
            print('Measured document bytes', len(BODIES[path]), flush=True)
    finally:
        server.shutdown()
        server.server_close()
        thread.join()

    summary = []
    for body in BODIES.values():
        for engine in binaries:
            rows = [row for row in samples if row['bytes']==len(body) and row['engine']==engine]
            timing = [row for row in rows if row['track']=='timing' and row['correct']]
            memory = [row['sampled_peak_tree_rss_bytes'] for row in rows
                      if row['track']=='memory' and row['correct'] and row['tree_sampling_coverage_met']]
            latencies = [row['elapsed_ms'] for row in timing]
            summary.append(dict(engine=engine, bytes=len(body), correct=sum(row['correct'] for row in rows),
                                trials=len(rows), timing=len(timing), memory=len(memory),
                                p50_ms=statistics.median(latencies) if latencies else None,
                                p95_ms=percentile(latencies,.95) if latencies else None,
                                median_wait4_cpu_ms=statistics.median(
                                    (row['wait4_user_s']+row['wait4_system_s'])*1000 for row in timing) if timing else None,
                                median_sampled_tree_rss_bytes=statistics.median(memory) if memory else None))
    after = pins()
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(), inputs_unchanged=before==after,
                  input_pins=before, memory_sampler_probe=sampler,
                  scope='Cold public CLI navigation and same JSON result on owned HTML fixtures. Padding uses quote-heavy comments.',
                  expected=EXPECTED, fixtures={path: dict(bytes=len(body), sha256=hashlib.sha256(body).hexdigest())
                                               for path,body in BODIES.items()},
                  commands=commands, preflight=preflight, summary=summary, samples=samples)
    args.output.write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(summary,indent=2))
    assert before == after
    assert all(row['correct']==35 for row in summary if row['engine']=='rook')


if __name__ == '__main__':
    main()
