#!/usr/bin/env python3
"""Actual broker/HTTP/OS-worker/DOM/V8 integration checks on owned fixtures."""
import gzip
import json
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT=Path(__file__).resolve().parents[1]


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else "target/release/rook").resolve()
    document_limit=json.loads((ROOT/'benchmarks/dom-capacity.json').read_text())['body_bytes']
    count=0
    with tempfile.TemporaryDirectory(prefix="rook-browser-check-") as temporary:
        directory=Path(temporary)

        def page(html,actions=None,source="",ok=True,expected=None,**options):
            nonlocal count
            request={"html":html,"url":"https://example.test/", "source":source,"actions":actions or [],**options}
            path=directory/'request.json';path.write_text(json.dumps(request))
            process=subprocess.run([str(binary),'page',str(path),'--json'],capture_output=True,text=True,timeout=5)
            response=json.loads(process.stdout)
            assert response['ok'] is ok,(response,process.stderr)
            assert (process.returncode==0) is ok,(response,process.stderr)
            if expected:expected(response)
            count+=1
            return response

        result=page((ROOT/'benchmarks/fixtures/inline-dom.html').read_text())
        assert result['snapshot']['title']=='Ready' and result['snapshot']['text']=='Ready 20'
        source="<body><input id=name><button id=go onclick=\"document.getElementById('status').textContent='Hello '+document.getElementById('name').value\">Go</button><p id=status>Waiting</p><script>document.querySelector=()=>{throw new Error('spoofed query');};</script>"
        result=page(source,[{'type':'fill','selector':'#name','value':'Phúc'},{'type':'click','selector':'#go'}])
        assert any(node['text']=='Hello Phúc' for node in result['snapshot']['nodes'])
        injection="'); globalThis.pwned=true;//"
        result=page('<body><input id=x>',[{'type':'fill','selector':'#x','value':injection},{'type':'evaluate','source':"JSON.stringify({value:document.getElementById('x').value,pwned:typeof pwned})"}])
        assert json.loads(result['result'])=={'value':injection,'pwned':'undefined'}
        result=page("<head><script>if(document.body!==null)throw new Error('body appeared too early');document.addEventListener('DOMContentLoaded',()=>{document.title=document.readyState});window.addEventListener('load',()=>document.getElementById('state').textContent=document.readyState);</script></head><body><p id=state>waiting</p>")
        assert result['snapshot']['title']=='interactive' and result['snapshot']['text']=='complete'
        result=page("<body><p id=x>old</p><script>const p=document.createElement('p');p.id='new';p.textContent='created';document.body.appendChild(p);const x=document.getElementById('x');x.classList.add('one','two');x.remove();Promise.resolve().then(()=>p.setAttribute('data-done','yes'));</script>",source="JSON.stringify({removed:document.getElementById('x')===null,done:document.querySelector('#new').getAttribute('data-done')})")
        assert json.loads(result['result'])=={'removed':True,'done':'yes'}
        result=page("<body><p id=x>safe</p><template><script>document.getElementById('x').textContent='bad'</script></template>")
        assert result['snapshot']['text']=='safe'
        result=page('<body><input type=PASSWORD id=p>',[{'type':'fill','selector':'#p','value':'test-private-value'}])
        assert 'test-private-value' not in json.dumps(result['snapshot'])
        assert result['snapshot']['nodes'][0]['value']=='<redacted>'
        for html,action in [('<input id=x disabled>',{'type':'fill','selector':'#x','value':'no'}),('<input id=x readonly>',{'type':'fill','selector':'#x','value':'no'}),('<input id=x type=FILE>',{'type':'fill','selector':'#x','value':'/private/file'}),('<button id=x hidden>Hidden</button>',{'type':'click','selector':'#x'})]:page(html,[action],ok=False)
        page('<p>ready</p>',source="document.querySelector('p:hover')",ok=False)
        page('<script>while(true){}</script>',ok=False)
        result=page("<meta http-equiv=Content-Security-Policy content=\"script-src 'none'\"><p id=x>safe</p><script>document.getElementById('x').textContent='bad';</script><button id=b onclick=\"document.getElementById('x').textContent='bad'\">Go</button>",[{'type':'click','selector':'#b'}])
        assert 'bad' not in result['snapshot']['text']
        result=page('<p id=x>ready</p><script src="/unavailable.js"></script>')
        assert any('External script' in warning for warning in result['warnings'])
        result=page('<p id=x>Ready</p>',source="document.getElementById('x').textContent",capture_snapshot=False)
        assert 'snapshot' not in result and result['result']=='Ready'

        # Same parsed document/revision, then mutate before a node action:
        # the native Rust guard must reject it even without broker ref lookup.
        native_html='<body><button id=target>Target</button><p id=change>Old</p>'
        initial=page(native_html)
        node=next(n['id'] for n in initial['snapshot']['nodes'] if n['attributes'].get('id')=='target')
        native={'type':'click_node','node':node,'revision':initial['dom_revision']}
        page(native_html,[native])
        stale=page(native_html,[{'type':'evaluate','source':"document.getElementById('change').textContent='New'"},native],ok=False)
        assert 'stale DOM reference' in stale['error']

        class Handler(BaseHTTPRequestHandler):
            def log_message(self,*args):pass
            def do_GET(self):
                status=200;headers={"Content-Type":"text/html; charset=utf-8"}
                if self.path=='/private':status=302;headers['Location']='http://169.254.169.254/latest/meta-data/';body=b''
                elif self.path=='/cycle':status=302;headers['Location']='/cycle';body=b''
                elif self.path=='/csp':headers['Content-Security-Policy']="script-src 'none'";body=b"<p id=x>Safe</p><script>document.getElementById('x').textContent='bad';</script>"
                elif self.path=='/oversized':body=b'x'*(document_limit+1)
                elif self.path=='/gzip-bomb':body=gzip.compress(b'x'*(document_limit+1));headers['Content-Encoding']='gzip'
                elif self.path=='/utf16-bom':body=b'\xff\xfe'
                elif self.path=='/plain':headers['Content-Type']='text/plain';body=b'<script>bad()</script>'
                elif self.path=='/redirect':status=302;headers['Location']='/inline-dom.html';body=b''
                else:body=(ROOT/'benchmarks/fixtures'/self.path.lstrip('/')).read_bytes()
                self.send_response(status)
                for key,value in headers.items():self.send_header(key,value)
                self.send_header('Content-Length',str(len(body)));self.end_headers()
                try:self.wfile.write(body)
                except (BrokenPipeError,ConnectionResetError):pass

        server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
        thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
        origin=f'http://127.0.0.1:{server.server_port}'

        def navigate(path,ok=True,allow=True):
            nonlocal count
            command=[str(binary),'open',origin+path]
            if allow:command+=['--allow-loopback-origin',origin]
            command+=['--json']
            process=subprocess.run(command,capture_output=True,text=True,timeout=15)
            response=json.loads(process.stdout);assert response['ok'] is ok,(path,response['error'],process.stderr[-1024:])
            assert (process.returncode==0) is ok
            count+=1;return response

        try:
            result=navigate('/static.html');assert result['snapshot']['title']=='Rook baseline' and result['http_status']==200
            result=navigate('/redirect');assert result['snapshot']['title']=='Ready' and result['url'].endswith('/inline-dom.html')
            navigate('/static.html',ok=False,allow=False)
            for path in ['/private','/cycle']:navigate(path,ok=False)
            for path in ['/oversized','/gzip-bomb']:
                assert 'document body limit exceeded' in navigate(path,ok=False)['error']
            result=navigate('/utf16-bom');assert result['snapshot']['text']=='' and result['document_complete']
            result=navigate('/csp');assert result['snapshot']['text']=='Safe' and any('CSP' in warning for warning in result['warnings'])
            result=navigate('/plain');assert result['snapshot']['text']=='<script>bad()</script>'
        finally:server.shutdown();server.server_close();thread.join()

        subprocess.run(['/usr/bin/openssl','req','-x509','-newkey','rsa:2048','-nodes','-keyout',str(directory/'key.pem'),'-out',str(directory/'cert.pem'),'-days','1','-subj','/CN=localhost'],capture_output=True,check=True,timeout=10)
        tls=ThreadingHTTPServer(('127.0.0.1',0),Handler);context=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);context.load_cert_chain(directory/'cert.pem',directory/'key.pem');tls.socket=context.wrap_socket(tls.socket,server_side=True)
        tls_thread=threading.Thread(target=tls.serve_forever,daemon=True);tls_thread.start()
        try:
            origin=f'https://127.0.0.1:{tls.server_port}'
            result=navigate('/static.html',ok=False);assert 'transport' in result['error']
        finally:tls.shutdown();tls.server_close();tls_thread.join()
    print(f'{count} browser/HTTP/DOM integration checks passed; HTML5/CSS/layout coverage remains partial.')


if __name__=='__main__':main()
