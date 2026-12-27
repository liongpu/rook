#!/usr/bin/env python3
"""Check decoded markup at the real script/CSP/URL/ref authority boundaries."""
import datetime
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import select
import subprocess
import sys
import threading
import time

ROOT = Path(__file__).resolve().parents[1]


def main():
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release/rook').resolve()
    hits = []
    rows = []
    def inputs():
        return {'harness_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                'executables_sha256': {n: hashlib.sha256((binary.parent / n).read_bytes()).hexdigest() for n in ['rook', 'rook-worker']}}
    before = inputs()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass
        def do_GET(self):
            hits.append(self.path)
            body = b'globalThis.entityAllowed=1'
            self.send_response(200)
            self.send_header('Content-Type', 'text/javascript')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    origin = f'http://127.0.0.1:{server.server_port}'
    proc = subprocess.Popen([str(binary), 'agent', '--allow-loopback-origin', origin], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    seq = 0
    def call(method, ok=True, **params):
        nonlocal seq
        seq += 1
        proc.stdin.write((json.dumps({'id': seq, 'method': method, 'params': params}) + '\n').encode())
        proc.stdin.flush()
        assert select.select([proc.stdout], [], [], 15)[0], ('timeout', method)
        reply = json.loads(proc.stdout.readline(512 * 1024))
        assert reply['id'] == seq and reply['ok'] == ok, reply
        return reply.get('result', reply)
    def check(name, actual, expected=True):
        rows.append({'name': name, 'actual': actual, 'expected': expected, 'correct': actual == expected})
        assert actual == expected, rows[-1]
    def load(html):
        return call('load', session=session, url=origin + '/doc', html=html)
    def ev(source):
        return call('evaluate', session=session, source=source)
    def value(source):
        return ev(source)['page']['result']
    def ref(page, id):
        return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id') == id)
    try:
        session = call('session.create')['session']
        load('<script src="/allow&#101;d.js"></script>')
        check('decoded-script-src-loads-authorized-target', value('String(entityAllowed)'), '1')
        check('authorized-script-only', hits, ['/allowed.js'])
        page = load('<meta http-equiv="content-securit&#121;-policy" content="script-src none"><script src="/blocked.js"></script><script>globalThis.entityForbidden=1</script>')
        check('decoded-meta-CSP-blocks-inline-script', value('typeof entityForbidden'), 'undefined')
        check('decoded-CSP-warning', any('CSP' in w for w in page['page']['warnings']))
        check('CSP-did-not-request-script', hits, ['/allowed.js'])
        load('<p id=out>Before</p><button id=go onclick="document.getElementById(&#39;out&#39;).textContent=&#39;Done&#39;">Go</button>')
        page = call('snapshot', session=session)
        call('click', session=session, ref=ref(page, 'go'))
        check('decoded-handler-attribute-activates-on-click', value('document.getElementById("out").textContent'), 'Done')
        load('<div id=host></div>')
        check('encoded-script-markup-is-only-text', value('const x=document.getElementById("host");x.innerHTML="&lt;script src=/blocked.js&gt;globalThis.entityForbidden=1&lt;/script&gt;";JSON.stringify([x.childNodes.length,x.firstChild.nodeType,typeof entityForbidden])'), '[1,3,"undefined"]')
        check('encoded-markup-has-no-network', hits, ['/allowed.js'])
        load('<a id=bad href="http&#58;//169.254.169.254/latest/meta-data/">Private</a>')
        page = ev('document.getElementById("bad").getAttribute("href")')
        check('native-snapshot-has-decoded-URL', page['page']['result'], 'http://169.254.169.254/latest/meta-data/')
        denied = call('click', ok=False, session=session, ref=ref(page, 'bad'))
        check('decoded-private-URL-denied-by-broker', 'network policy blocked a non-public address' in str(denied))
        check('denied-navigation-invalidates-realm', call('snapshot', ok=False, session=session)['ok'], False)
        load('<p id=out>Before</p><script>setTimeout(()=>document.getElementById("out").innerHTML="&copycat",100)</script>')
        # Ref is from this fresh response; the next mutation happens while idle.
        page = call('snapshot', session=session)
        old = ref(page, 'out')
        time.sleep(.25)
        denied = call('click', ok=False, session=session, ref=old)
        check('idle-decoded-fragment-invalidates-native-ref', 'stale' in str(denied) or 'changed' in str(denied))
        check('idle-fragment-output', value('document.getElementById("out").textContent'), '©cat')
        load('<p>Fresh</p>')
        check('recovery-does-not-share-page-globals', value('typeof entityAllowed'), 'undefined')
        check('no-forbidden-probe-request', hits, ['/allowed.js'])
        call('session.close', session=session)
        proc.stdin.close()
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        server.shutdown()
        server.server_close()
        thread.join()
    assert before == inputs()
    report = {'generated_utc': datetime.datetime.now(datetime.timezone.utc).isoformat(), 'scope': 'real broker/OS-sandbox decoded script URL/CSP/markup/handler/SSRF/navigation reset/idle refs; no sanitization or full policy claim', **before, 'inputs_unchanged': True, 'http_requests': hits, 'results': rows}
    (ROOT / 'reports/latest/entities-isolation.json').write_text(json.dumps(report, indent=2) + '\n')
    print(f'{len(rows)} entity authority checks passed')


if __name__ == '__main__':
    main()
