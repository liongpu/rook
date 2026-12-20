#!/usr/bin/env python3
"""Real native MCP lifecycle, isolation, ref, policy and transport-bound checks."""
import argparse
import datetime
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import psutil
import subprocess
import sys
import threading
import time
sys.dont_write_bytecode = True
from mcp_client import McpClient

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', nargs='?', type=Path, default=Path('target/release/rook'))
    parser.add_argument('--output', type=Path, default=ROOT / 'reports/latest/mcp-correctness.json')
    args = parser.parse_args()
    binary = args.rook.resolve()
    def inputs():
        return {'harness_sha256': {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in [Path(__file__), ROOT/'scripts/mcp_client.py']},
                'executables_sha256': {n: hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook', 'rook-worker']}}
    before = inputs()
    rows = []
    def check(name, actual, expected=True):
        rows.append({'name': name, 'actual': actual, 'expected': expected, 'correct': actual == expected})
        assert actual == expected, rows[-1]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args): pass
        def do_GET(self):
            body = b'<title>Next</title><p id=out>Arrived</p>' if self.path == '/next' else b'<title>First</title><a id=next href=/next>Next</a>'
            self.send_response(200); self.send_header('Content-Type', 'text/html'); self.send_header('Content-Length', str(len(body))); self.end_headers(); self.wfile.write(body)
    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True); thread.start()
    origin = f'http://127.0.0.1:{server.server_port}'
    c = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
    def tool(name, args=None, ok=True):
        reply = c.call('tools/call', {'name': 'rook_'+name, 'arguments': args or {}})
        assert 'error' not in reply, reply
        check('tool-result-'+name, not reply['result'].get('isError', False), ok)
        return json.loads(reply['result']['content'][0]['text'])
    def page(name, session, ok=True, **params): return tool(name, {'session': session, **params}, ok=ok)
    def ref(page, name): return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id') == name)
    try:
        check('preinitialize-tools-denied', c.call('tools/list')['error']['code'], -32002)
        c.send({'jsonrpc': '2.0', 'method': 'tools/call', 'params': {'name': 'rook_session_create'}})
        check('notification-has-no-reply', c.call('ping')['result'], {})
        check('notification-created-no-worker', len(psutil.Process(c.proc.pid).children(recursive=True)), 0)
        check('malformed-initialize-does-not-advance', c.call('initialize', {'protocolVersion':'2024-11-05'})['error']['code'], -32602)
        negotiated = c.initialize()
        check('legacy-version-negotiated', negotiated['initialize']['protocolVersion'], '2024-11-05')
        check('twenty-two-native-tools', len(negotiated['tools']), 22)
        check('strict-tool-schemas', all(t['inputSchema'].get('additionalProperties') is False for t in negotiated['tools']))
        check('unknown-method', c.call('resources/list')['error']['code'], -32601)
        for arguments in [[], None, 1, 'x']:
            r = c.call('tools/call', {'name':'rook_session_create','arguments':arguments})
            check('invalid-native-arguments-'+repr(arguments), r['error']['code'], -32602)
        rejected = tool('session_create', {'resource_reply': {}}, ok=False)
        check('native-input-error-is-tool-error', 'invalid parameters:' in rejected['error'])
        check('invalid-arguments-created-no-worker', len(psutil.Process(c.proc.pid).children(recursive=True)), 0)
        a = tool('session_create')['session']; b = tool('session_create')['session']
        first = page('load', a, html='<title>MCP</title><input id=name><button id=go onclick="document.getElementById(\'out\').textContent=\'Hello \'+document.getElementById(\'name\').value">Go</button><p id=out>Waiting</p><script>globalThis.secret=123;document.querySelector=()=>{throw new Error("spoofed")}</script>', url=origin+'/')
        page('load', b, html='<p>Separate</p>')
        page('click', b, ref=ref(first, 'go'), ok=False)
        check('session-isolation', page('evaluate', b, source='typeof secret')['page']['result'], 'undefined')
        fake_line = json.dumps({'jsonrpc':'2.0','id':999})+'\nextra'
        encoded = page('evaluate', b, source='console.log('+json.dumps(fake_line)+');42')
        check('page-console-cannot-inject-transport', encoded['page']['result'], '42')
        check('page-console-remains-result-data', encoded['page']['console'], [fake_line])
        filled = page('fill', a, ref=ref(first, 'name'), value='Phúc')
        page('click', a, ref=ref(first, 'go'), ok=False)
        page('click', a, ref=ref(filled, 'go'))
        check('native-fill-click-extract', json.loads(page('extract', a, selector='#out')['page']['result']), ['Hello Phúc'])
        check('native-wait-true', page('wait', a, selector='#out', timeout_ms=0)['condition_met'])
        check('native-wait-timeout', page('wait', a, selector='#absent', timeout_ms=0)['condition_met'], False)
        r = c.call('tools/call', {'name':'rook_wait','arguments':{'session':a,'selector':'#out','timeout_ms':2001}})
        check('native-timeout-bound', r['result']['isError'])
        linked = page('navigate', a, url=origin+'/')
        followed = page('click', a, ref=ref(linked, 'next'))
        check('broker-navigation', followed['page']['url'], origin+'/next')
        check('navigation-new-realm', page('evaluate', a, source='typeof secret')['page']['result'], 'undefined')
        denied = page('navigate', a, url='http://169.254.169.254/latest/meta-data/', ok=False)
        check('SSRF-denied', 'network policy blocked a non-public address' in str(denied))
        page('snapshot', a, ok=False)
        idle = page('load', a, html='<button id=idle>Go</button><script>setTimeout(()=>document.getElementById("idle").textContent="Changed",100)</script>')
        time.sleep(.25)
        rejected = page('click', a, ref=ref(idle, 'idle'), ok=False)
        check('idle-stale-ref', 'stale' in str(rejected) or 'changed' in str(rejected))
        check('idle-fresh-snapshot', 'Changed' in page('snapshot', a)['page']['snapshot']['text'])
        page('evaluate', a, source='while(true){}', ok=False)
        page('snapshot', a, ok=False)
        page('load', a, html='<p>Recovered</p>')
        check('realm-recovery', page('evaluate', a, source='21*2')['page']['result'], '42')
        d = tool('session_create')['session']; e = tool('session_create')['session']
        check('native-four-session-cap', 'session limit exceeded' in str(tool('session_create', ok=False)))
        tool('session_close', {'session':d}); tool('session_close', {'session':e})
        children = psutil.Process(c.proc.pid).children(recursive=True)
        check('persistent-sandbox-workers', len(children), 2)
        c.close()
        check('EOF-reaps-sessions', all(not p.is_running() for p in children))
        for payload in [b'x'*(512*1024+1), b'{"jsonrpc":"2.0"}']:
            r = subprocess.run([str(binary),'mcp','--json'],input=payload,capture_output=True,timeout=5)
            check('frame-error-fails-closed', r.returncode != 0 and b'frame' in r.stderr and not r.stdout)
        # Force a reply that fits native IPC, but grows beyond MCP framing after
        # JSON-in-text escaping. No partial frame may be published; EOF reaps it.
        large = McpClient([str(binary), 'mcp'])
        try:
            large.initialize(); session = json.loads(large.tool('rook_session_create'))['session']
            large.tool('rook_load', {'session':session,'html':'<p>'+'"'*65000+'</p>'})
            children = psutil.Process(large.proc.pid).children(recursive=True)
            failed = False
            try:
                large.tool('rook_evaluate', {'session':session,'source':'console.log(String.fromCharCode(34).repeat(60000));String.fromCharCode(34).repeat(60000)'})
            except RuntimeError as error:
                failed = 'stdout closed' in str(error)
            large.proc.wait(timeout=5)
            large.close(strict=False)
            check('response-size-fails-before-frame-write', failed and large.proc.returncode != 0 and b'MCP response size limit' in large.stderr_tail)
            check('response-error-reaps-worker', all(not p.is_running() for p in children))
        finally: large.close(strict=False)
    finally:
        c.close(strict=False); server.shutdown(); server.server_close(); thread.join()
    assert before == inputs()
    report = {'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(), 'scope':'native MCP stdio lifecycle, existing session/ref/OS sandbox/broker authority and frame/reap checks; not full MCP certification or security audit', **before, 'inputs_unchanged':True, 'results':rows}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{len(rows)} native MCP checks passed')


if __name__ == '__main__': main()
