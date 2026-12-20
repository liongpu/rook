#!/usr/bin/env python3
"""Actual owned HTTP byte decoding in Rook and installed Chrome. No timing claim."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading,time,urllib.parse
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from chrome_pipe import ChromePipe
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/encoding-correctness.json');corpus=json.loads((R/'benchmarks/encoding.json').read_text());hits=[];rows=[];context=None;sid=None
    paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',R/'benchmarks/encoding.json',R/'crates/rook-net/data/encodings.json',R/'build/encoding-dependencies.json',binary,binary.parent/'rook-worker'];pins=lambda:{str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urllib.parse.urlsplit(self.path).path;hits.append(self.path)
            if path.startswith('/case/'):
                case=corpus[int(path[6:])];body=bytes.fromhex(case['body_hex']);mime=case['content_type']
            else:body=b'';mime='text/plain'
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe()
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    try:
        client.initialize()
        for i,case in enumerate(corpus):
            url=origin+'/case/'+str(i);enabled=case.get('scripting_enabled',True);expr='[document.characterSet,document.getElementById("p")?.textContent??null]';expected=case['expected']
            if 'extra_expression' in case:expr='['+expr+','+case['extra_expression']+']';expected=[expected,case['extra_expected']]
            sid=tool('session_create',scripting_enabled=enabled)['session']
            try:tool('navigate',session=sid,url=url);native=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+expr+')')['page']['result'])
            except Exception as error:native={'error':str(error)}
            finally:tool('session_close',session=sid);sid=None
            cs,context=chrome.create('');chrome.call('Emulation.setScriptExecutionDisabled',dict(value=not enabled),cs);chrome.call('Page.navigate',dict(url=url),cs)
            for _ in range(200):
                if chrome.evaluate(cs,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
                time.sleep(.01)
            else:raise RuntimeError('Chrome byte document did not finish: '+case['name'])
            reference=chrome.evaluate(cs,expr);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
            row=dict(name=case['name'],expected=expected,rook=native,chrome=reference,native_correct=native==expected,chrome_correct=reference==case.get('chrome_expected',expected),shared=case.get('chrome_expected',expected)==expected);rows.append(row);print(case['name'],row['native_correct'],row['chrome_correct'],flush=True)
    finally:
        if sid:tool('session_close',session=sid)
        client.close()
        if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
        chrome.close();server.shutdown();server.server_close();thread.join()
        output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned complete byte documents, all 228 independently pinned WHATWG labels, selected malformed/selection/codec boundaries; buffered selection before VM, no dynamic document.write/parser restart/history/encoding inheritance or complete WPT/Encoding/HTML conformance claim',input_sha256=before,inputs_unchanged=before==pins(),chrome_version=chrome.version,requests=hits,results=rows),ensure_ascii=False,indent=2)+'\n')
    require(before==pins(),'Byte decoding harness inputs changed');require(len(rows)==len(corpus) and all(r['native_correct'] and r['chrome_correct'] for r in rows),'Byte decoding mismatch; inspect '+str(output));print({'cases':len(rows),'shared':sum(r['shared'] for r in rows)},flush=True)
if __name__=='__main__':main()
