#!/usr/bin/env python3
"""Owned slow-resource/unfinished-parser regression, not a performance benchmark."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.dont_write_bytecode = True
from chrome_pipe import ChromePipe, CHROME
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]
DELAY = 2.3  # Cross the unchanged 2-second worker Wait boundary.
BOOT = '''<script>globalThis.executions=0;globalThis.domEvents=0;globalThis.loadEvents=0;
document.addEventListener('DOMContentLoaded',()=>domEvents++);
window.addEventListener('load',()=>{loadEvents++;document.documentElement.setAttribute('data-ready','')});</script>'''
ONCE = '<script>executions++;</script>'
CASES = {
    'head-sheet': '<head>'+BOOT+'<link rel=stylesheet href="/slow.css">'+ONCE+'</head><body><p id=out>Ready</p>',
    'body-sheet': '<head>'+BOOT+'</head><body><link rel=stylesheet href="/slow.css">'+ONCE+'<p id=out>Ready</p>',
    'failed-sheet': '<head>'+BOOT+'<link rel=stylesheet href="/missing.css">'+ONCE+'</head><body><p id=out>Ready</p>',
    'module-await': BOOT+'<script type=module>await new Promise(r=>setTimeout(r,2300));executions++;document.documentElement.setAttribute("data-module-done","");</script><p id=out>Ready</p>',
}
EXPR = 'JSON.stringify([document.readyState,executions,domEvents,loadEvents,getComputedStyle(document.getElementById("out")).color,document.getElementById("out").textContent])'


def require(value, message):
    if not value:
        raise RuntimeError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', nargs='?', type=Path, default=ROOT/'target/release/rook')
    parser.add_argument('--output', type=Path, default=ROOT/'reports/latest/loading-wait.json')
    args = parser.parse_args()
    binary = args.rook.resolve()
    paths = [Path(__file__), ROOT/'scripts/mcp_client.py', ROOT/'scripts/chrome_pipe.py',
             binary, binary.parent/'rook-worker', CHROME,
             Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    pins = lambda: {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before = pins()
    hits = []
    lock = threading.Lock()
    rows, authority = [], []
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Owned GET-only delayed CSS/head/body/error and module TLA across finite Wait expiry, actual Chrome output reference, stale refs, state isolation and unchanged cumulative loading deadline. Not website-wide compatibility, timing superiority or production isolation.',
                  delay_s=DELAY, input_sha256=before, results=rows, authority=authority,
                  HTTP_requests=hits, fatal_error=None)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            with lock:
                hits.append(self.path)
            path = self.path.split('?', 1)[0]
            if path in ['/slow.css', '/missing.css']:
                time.sleep(DELAY)
                body, mime = b'#out{color:rgb(1,2,3)}', 'text/css'
                status = 404 if path == '/missing.css' else 200
            elif path.startswith('/case/') and path.split('/')[-1] in CASES:
                body = ('<!doctype html>'+CASES[path.split('/')[-1]]).encode()
                mime, status = 'text/html', 200
            elif path == '/never':
                body = b'<!doctype html><script src=/deadline-1.js></script><script src=/deadline-2.js></script><script src=/deadline-3.js></script><p>Pending</p>'
                mime, status = 'text/html', 200
            elif path.startswith('/deadline-'):
                time.sleep(4.2)
                body, mime, status = b'void 0;', 'text/javascript', 200
            elif path == '/expired-sheets':
                links = ''.join(f'<link rel="stylesheet" href="/expired-{n}.css">' for n in range(5))
                body = ('<!doctype html>'+links+'<p id=expired>Still readable</p>').encode()
                mime, status = 'text/html', 200
            elif path.startswith('/expired-') and path.endswith('.css'):
                time.sleep(5.7)
                body, mime, status = b'#expired{color:green}', 'text/css', 200
            else:
                body, mime, status = b'<!doctype html><p id=fresh>Fresh</p>', 'text/html', 200
            self.send_response(status)
            self.send_header('Content-Type', mime+';charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    origin = 'http://127.0.0.1:'+str(server.server_port)
    client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
    chrome, context = None, None
    cleanup = report['cleanup'] = dict(clean_exit=False)

    def tool(name, **kw):
        return json.loads(client.tool('rook_'+name, kw))

    def check(name, actual, expected):
        row = dict(name=name, actual=actual, expected=expected, correct=actual == expected)
        authority.append(row)
        require(row['correct'], row)

    try:
        client.initialize()
        sid = tool('session_create')['session']
        other = tool('session_create')['session']
        tool('navigate', session=other, url=origin+'/fresh')
        tool('evaluate', session=other, source='globalThis.kept=42;sessionStorage.setItem("kept","other")')
        chrome = ChromePipe()
        report['chrome_version'] = chrome.version
        for name in CASES:
            samples = {}
            timings = {}
            for engine in ['rook', 'chrome']:
                url = origin+'/case/'+engine+'/'+name
                started = time.monotonic()
                if engine == 'rook':
                    r = tool('navigate', session=sid, url=url)
                    require(r['page']['document_complete'] and r['page']['realm_valid'], 'Completed healthy realm required')
                    if name == 'module-await':
                        # TLA does not hold the document load event. Await its
                        # separate marker across two bounded selector waits.
                        for _ in range(2):
                            if tool('wait', session=sid, selector='[data-module-done]', timeout_ms=2000)['condition_met']:
                                break
                        else:
                            raise RuntimeError('Native module result deadline')
                    samples[engine] = json.loads(tool('evaluate', session=sid, source=EXPR)['page']['result'])
                else:
                    cs, context = chrome.create('')
                    chrome.call('Page.navigate', dict(url=url), cs)
                    for _ in range(600):
                        if chrome.evaluate(cs, 'location.href==='+json.dumps(url)+'&&document.documentElement!==null&&document.documentElement.hasAttribute("data-ready")&&globalThis.executions===1'):
                            break
                        time.sleep(.01)
                    else:
                        raise RuntimeError('Chrome slow-resource readiness deadline')
                    samples[engine] = json.loads(chrome.evaluate(cs, EXPR))
                    chrome.call('Target.disposeBrowserContext', dict(browserContextId=context))
                    context = None
                # Wall time is coverage evidence, never a relative speed claim.
                timings[engine] = time.monotonic()-started
                print(name, engine, timings[engine], samples[engine], flush=True)
                require(timings[engine] >= DELAY-.03, {'error':'Delayed fixture did not cross finite Wait', 'case':name, 'engine':engine, 'elapsed_s':timings[engine], 'actual':samples[engine]})
            expected = ['complete', 1, 1, 1, 'rgb(1, 2, 3)' if name.endswith('sheet') and name != 'failed-sheet' else 'rgb(0, 0, 0)', 'Ready']
            row = dict(name=name, expected=expected, elapsed_s=timings, **samples, correct=all(v == expected for v in samples.values()))
            rows.append(row)
            require(row['correct'], row)
            print(name, 'correct', flush=True)
        check('CSS-request-count-no-replay', [hits.count('/slow.css'), hits.count('/missing.css')], [4, 2])
        snap = tool('snapshot', session=sid)['page']['snapshot']
        old = next(n['ref'] for n in snap['nodes'] if n['attributes'].get('id') == 'out')
        destination = origin+'/case/rook/head-sheet'
        completed = tool('navigate', session=sid, url=destination, capture_snapshot=False)
        page = completed['page']
        require(page['document_complete'] and page['realm_valid'] and page['url'] == destination
                and page['http_status'] == 200 and 'snapshot' not in page, completed)
        rejected = False
        try:
            tool('click', session=sid, ref=old)
        except McpToolError:
            rejected = True
        check('pre-navigation-reference-expired', rejected, True)
        fresh_url = origin+'/fresh'
        followed = tool('evaluate', session=sid,
                        source='location.href = ' + json.dumps(fresh_url), capture_snapshot=False)
        page = followed['page']
        require(followed['navigations'] == [fresh_url] and page['url'] == fresh_url
                and page['document_complete'] and page['realm_valid'] and page['http_status'] == 200
                and 'snapshot' not in page, followed)
        snapshot = tool('snapshot', session=sid)['page']['snapshot']
        require(any(n['attributes'].get('id') == 'fresh' for n in snapshot['nodes']), snapshot)
        report['snapshot_optout'] = dict(delayed_load_complete=True, followed_navigation=True,
                                         invalidated_old_ref=rejected, explicit_snapshot_recovered=True)
        check('second-session-state-preserved', json.loads(tool('evaluate', session=other, source='JSON.stringify([kept,sessionStorage.getItem("kept")])')['page']['result']), [42, 'other'])
        started = time.monotonic()
        failure = None
        try:
            tool('navigate', session=sid, url=origin+'/never')
        except McpToolError as error:
            failure = str(error)
        elapsed = time.monotonic()-started
        check('slow-classic-resources-cumulative-deadline', failure is not None and 'document script loading deadline exceeded' in failure and 11.9 <= elapsed < 15, True)
        report['deadline_failure'] = dict(error=failure, elapsed_s=elapsed)
        tool('navigate', session=sid, url=origin+'/fresh')
        check('fresh-document-recovers-after-deadline', tool('evaluate', session=sid, source='document.getElementById("fresh").textContent')['page']['result'], 'Fresh')
        started = time.monotonic()
        slow = tool('navigate', session=sid, url=origin+'/expired-sheets')['page']
        elapsed = time.monotonic()-started
        readable = tool('evaluate', session=sid, source='document.getElementById("expired").textContent')['page']['result']
        report['expired_sheets'] = dict(elapsed_s=elapsed, warnings=slow['warnings'], output=readable)
        check('expired-stylesheets-keep-the-document-usable',
              slow['document_complete'] and slow['realm_valid'] and readable == 'Still readable'
              and any('deadline' in str(warning) for warning in slow['warnings'])
              and 9.5 <= elapsed < 14.5, True)
        tool('session_close', session=sid)
        tool('session_close', session=other)
    except Exception as error:
        report['fatal_error'] = str(error)
        raise
    finally:
        try:
            client.close()
            if chrome:
                if context:
                    chrome.call('Target.disposeBrowserContext', dict(browserContextId=context))
                chrome.close()
            cleanup['clean_exit'] = True
        finally:
            server.shutdown()
            server.server_close()
            thread.join()
            report['inputs_unchanged'] = before == pins()
            out = args.output
            out.write_text(json.dumps(report, indent=2)+'\n')
    require(report['inputs_unchanged'] and len(rows) == 4 and len(authority) == 6, 'Loading-wait suite incomplete or inputs changed')
    print(dict(shared_cases=len(rows), authority_checks=len(authority)))


if __name__ == '__main__':
    main()
