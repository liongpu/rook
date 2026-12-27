#!/usr/bin/env python3
"""Real native MCP focus/keyboard authority, recovery and network checks."""
import datetime
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
import threading
import time
sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]


def main():
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release/rook').resolve()
    def inputs():
        return {'harness_sha256': {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in [Path(__file__), ROOT/'scripts/mcp_client.py']},
                'executables_sha256': {n: hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook', 'rook-worker']}}
    before = inputs()
    rows = []
    hits = []
    def check(name, actual, expected=True):
        rows.append({'name': name, 'actual': actual, 'expected': expected, 'correct': actual == expected})
        assert actual == expected, rows[-1]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args): pass
        def do_GET(self):
            hits.append(self.path)
            body = b'<title>Next</title><p>Arrived</p>'
            self.send_response(200); self.send_header('Content-Type', 'text/html'); self.send_header('Content-Length', str(len(body))); self.end_headers(); self.wfile.write(body)
    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True); thread.start()
    origin = f'http://127.0.0.1:{server.server_port}'
    c = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
    def tool(name, session=None, **params):
        if session is not None: params['session'] = session
        return json.loads(c.tool('rook_'+name, params))
    def ref(page, name): return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id') == name)
    def evaluate(source, session): return tool('evaluate', session, source=source)['page']['result']
    # Preserve rejection details while comparing a boolean result.
    def reject(name, method, session, **params):
        try: tool(method, session, **params)
        except McpToolError as error:
            rows.append({'name': name, 'correct': True, 'expected': 'native tool rejection', 'actual': str(error)})
            return
        raise AssertionError('Expected rejection: '+name)
    try:
        catalog = c.initialize()['tools']
        check('keyboard-schema-min-length', next(t for t in catalog if t['name']=='rook_press_key')['inputSchema']['properties']['key']['minLength'], 1)
        a = tool('session_create')['session']; b = tool('session_create')['session']
        base = '<input id=name value=initial><button id=go type=button>Go</button><a id=next href=/next>Next</a><p id=out>Waiting</p>'
        setup = '<script>globalThis.trace=[];document.getElementById("name").addEventListener("keydown",e=>{trace.push([e.key,e.code,e.keyCode,e.isTrusted,e instanceof KeyboardEvent,document.activeElement.id]);if(e.key==="Enter"){e.preventDefault();setTimeout(()=>{document.getElementById("out").textContent="Hello "+document.getElementById("name").value;document.getElementById("out").setAttribute("data-done","")},20)}});</script>'
        first = tool('load', a, html=base+setup, url=origin+'/')
        tool('load', b, html=base, url=origin+'/')
        reject('foreign-session-focus-ref', 'focus', b, ref=ref(first,'name'))
        focused = tool('focus', a, ref=ref(first,'name'))
        check('native-focus', evaluate('document.activeElement.id',a), 'name')
        reject('focus-invalidates-old-ref', 'press_key', a, ref=ref(first,'name'), key='Enter')
        fresh = tool('snapshot',a)
        filled = tool('fill', a, ref=ref(fresh,'name'), value='Mình')
        tool('press_key', a, ref=ref(filled,'name'), key='Enter')
        check('timer-readiness', tool('wait',a,selector='[data-done]',timeout_ms=1000)['condition_met'])
        check('native-form-keyboard-flow', json.loads(evaluate('JSON.stringify([document.getElementById("out").textContent,trace])',a)), ['Hello Mình', [['Enter','Enter',13,False,True,'name']]])
        fresh = tool('snapshot',a)
        for key in ['ab','Control+A','Shift+Enter','', 'Enter\n']:
            reject('unsupported-key-'+repr(key),'press_key',a,ref=ref(fresh,'go'),key=key)
            fresh = tool('snapshot',a)
        check('invalid-keys-preserve-realm', evaluate('document.getElementById("out").textContent',a), 'Hello Mình')
        for html in ['<input id=x disabled>', '<div inert><input id=x></div>', '<div hidden><input id=x></div>', '<input id=x type=hidden>', '<div id=x></div>', '<fieldset disabled><input id=x></fieldset>']:
            loaded = tool('load',a,html=html)
            refs=[n['ref'] for n in loaded['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x']
            if not refs:
                check('unavailable-target-not-published-'+html,refs,[])
                continue
            reject('invalid-native-focus-'+html,'focus',a,ref=refs[0])
            loaded = tool('snapshot',a)
            reject('invalid-native-key-'+html,'press_key',a,ref=ref(loaded,'x'),key='Enter')
        forged = tool('load',a,html='<div id=x></div><script>const x=document.getElementById("x");Object.defineProperty(x,"tagName",{value:"INPUT"});Object.defineProperty(x,"namespaceURI",{value:"http://www.w3.org/1999/xhtml"});x.focus=()=>{};</script>')
        reject('page-properties-cannot-forge-focusability','focus',a,ref=ref(forged,'x'))
        for namespace in ['urn:page','http://www.w3.org/2000/svg']:
            tool('load',a,html='<p>Foreign</p>')
            made = tool('evaluate',a,source='const x=document.createElementNS('+json.dumps(namespace)+',"input");x.id="x";x.setAttribute("tabindex","0");document.body.appendChild(x)')
            reject('foreign-focus-'+namespace,'focus',a,ref=ref(made,'x'))
        # Controller uses captured dispatch/focus wrappers and native default eligibility.
        loaded = tool('load',a,html=base+'<script>globalThis.trace=[];const b=document.getElementById("go");b.addEventListener("keydown",e=>trace.push("down"));b.addEventListener("keyup",e=>trace.push("up"));b.addEventListener("click",()=>trace.push("click"));b.focus=()=>{throw Error("spoof focus")};b.dispatchEvent=()=>{throw Error("spoof dispatch")};EventTarget.prototype.dispatchEvent=()=>false;</script>',url=origin+'/')
        pressed = tool('press_key',a,ref=ref(loaded,'go'),key='Enter')
        check('captured-enter-default',json.loads(evaluate('JSON.stringify(trace)',a)),['down','click','up'])
        fresh = tool('snapshot',a);tool('press_key',a,ref=ref(fresh,'go'),key=' ')
        check('captured-space-default-on-keyup',json.loads(evaluate('JSON.stringify(trace)',a)),['down','click','up','down','up','click'])
        for hook in ['e.preventDefault()', 'this.disabled=true', 'this.remove()', 'document.getElementById("name").focus()', 'this.setAttribute("inert","")']:
            loaded = tool('load',a,html=base+'<script>globalThis.clicked=0;const b=document.getElementById("go");b.onclick=()=>clicked++;b.onkeydown=function(e){'+hook+'};Object.defineProperty(b,"disabled",{get(){return false},set(){this.setAttribute("disabled","")}});Object.defineProperty(b,"isConnected",{value:true});</script>',url=origin+'/')
            tool('press_key',a,ref=ref(loaded,'go'),key='Enter')
            check('keydown-revalidation-'+hook,evaluate('String(clicked)',a),'0')
        for key in ['Escape','ArrowUp','ArrowDown','ArrowLeft','ArrowRight','Home','End','PageUp','PageDown']:
            loaded = tool('load',a,html=base+'<script>globalThis.keys=[];const b=document.getElementById("go");b.onkeydown=e=>keys.push([e.key,e.type]);b.onkeyup=e=>keys.push([e.key,e.type]);b.onclick=()=>keys.push("click");</script>')
            tool('press_key',a,ref=ref(loaded,'go'),key=key)
            check('control-key-'+key,json.loads(evaluate('JSON.stringify(keys)',a)),[[key,'keydown'],[key,'keyup']])
        loaded = tool('load',a,html=base+'<script>globalThis.clicked=0;const b=document.getElementById("go");b.onclick=()=>clicked++;b.onkeyup=e=>e.preventDefault();</script>')
        tool('press_key',a,ref=ref(loaded,'go'),key=' ')
        check('space-keyup-cancellation',evaluate('String(clicked)',a),'0')
        loaded = tool('load',a,html=base+'<script>document.getElementById("name").onfocus=()=>document.getElementById("go").focus();globalThis.keyCount=0;document.getElementById("name").onkeydown=()=>keyCount++;</script>')
        tool('press_key',a,ref=ref(loaded,'name'),key='Enter')
        check('focus-handler-redirect-no-old-key',json.loads(evaluate('JSON.stringify([document.activeElement.id,keyCount])',a)),['go',0])
        loaded = tool('load',a,html=base,url=origin+'/')
        linked = tool('press_key',a,ref=ref(loaded,'next'),key='Enter')
        check('enter-link-broker-navigation',linked['page']['url'],origin+'/next')
        check('navigation-focus-reset',evaluate('document.activeElement===document.body',a),'true')
        check('separate-session-focus',evaluate('document.activeElement===document.body',b),'true')
        loaded = tool('load',a,html='<a id=x href="http://169.254.169.254/latest/meta-data/">Private</a>')
        reject('keyboard-navigation-SSRF-policy','press_key',a,ref=ref(loaded,'x'),key='Enter')
        reject('failed-navigation-realm-reset','snapshot',a)
        loaded = tool('load',a,html='<input id=x><script>setTimeout(()=>document.getElementById("x").focus(),50)</script>')
        time.sleep(.15)
        reject('idle-focus-stale-ref','press_key',a,ref=ref(loaded,'x'),key='Enter')
        check('idle-native-focus',evaluate('document.activeElement.id',a),'x')
        loaded = tool('load',a,html='<input id=x onkeydown="while(true){}">')
        reject('keyboard-handler-deadline','press_key',a,ref=ref(loaded,'x'),key='Enter')
        tool('load',a,html='<input id=x>')
        check('keyboard-deadline-recovery',evaluate('6*7',a),'42')
        tool('load', a, html="""
            <form id=form><input id=text value=initial><textarea id=area>initial</textarea></form>
            <script>
            const form = document.getElementById('form');
            const text = document.getElementById('text');
            const area = document.getElementById('area');
            globalThis.values = [];
            globalThis.formEvents = [];
            for (const field of [text, area]) {
                field.value = null;
                values.push([field.value, field.defaultValue]);
                field.value = 'changed';
            }
            form.addEventListener('reset', event => {
                formEvents.push([event.type, event.isTrusted, event.bubbles, event.cancelable, event.composed]);
                event.preventDefault();
            });
            text.addEventListener('select', event => {
                formEvents.push([event.type, event.isTrusted, event.bubbles, event.cancelable, event.composed]);
                globalThis.selectedEvent = event;
                document.body.id = 'selected';
            });
            Object.defineProperty(Object.prototype, 'composed', {value: true, configurable: true});
            Object.defineProperty(Object.prototype, 'cancelable', {value: true, configurable: true});
            form.reset();
            values.push([text.value, area.value]);
            text.setSelectionRange(1, 2);
            </script>
        """)
        check('form-selection-event-ready', tool('wait', a, selector='#selected', timeout_ms=1000)['condition_met'])
        check('form-values-null-and-canceled-reset', json.loads(evaluate('JSON.stringify(values)', a)),
              [['', 'initial'], ['', 'initial'], ['changed', 'changed']])
        check('native-reset-and-selection-event-flags', json.loads(evaluate('JSON.stringify(formEvents)', a)),
              [['reset', True, True, True, False], ['select', True, True, False, False]])
        check('script-redispatch-clears-trust', evaluate("""
            const target = document.getElementById('text');
            target.dispatchEvent(selectedEvent);
            String(selectedEvent.isTrusted)
        """, a), 'false')
        check('only-authorized-network',hits,['/next'])
        tool('session_close',a); tool('session_close',b); c.close()
    finally:
        if c.proc.poll() is None: c.abort()
        server.shutdown(); server.server_close(); thread.join()
    after = inputs()
    assert before == after, 'Interaction check inputs changed'
    report = {'generated_utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
              'scope': 'owned real native MCP focus/keyboard authority/recovery checks; synthetic untrusted events, no text editing or complete browser keyboard model',
              **before, 'inputs_unchanged': True, 'checks': len(rows), 'results': rows}
    (ROOT/'reports/latest/interaction-isolation.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({'checks':len(rows),'correct':sum(r['correct'] for r in rows)}))


if __name__ == '__main__': main()
