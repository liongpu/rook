#!/usr/bin/env python3
"""Exact owned scalar form HTTP bytes, including non-UTF8 bodies, against Chrome."""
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
    binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/encoding-forms.json');corpus=json.loads((R/'benchmarks/encoding-forms.json').read_text());hits={};rows=[];context=None;sid=None
    paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',R/'benchmarks/encoding-forms.json',binary,binary.parent/'rook-worker'];pins=lambda:{str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_POST(self):self.do_GET()
        def do_GET(self):
            path=urllib.parse.urlsplit(self.path).path
            if path.startswith('/case/'):
                _,_,engine,index=path.split('/');case=corpus[int(index)];mime='text/html;charset='+case['document_charset'];ac=case['accept_charset'];html='<!doctype html><form id=f action=/receipt/'+engine+'/'+index+' method='+case['method']+' enctype="'+case['enctype']+'"'+('' if ac is None else ' accept-charset="'+ac+'"')+'><input type=hidden name=_charset_ value=original><input id=q name=p><button id=go name=go value=yes>Send</button></form>'
                codec='utf-16le' if case['document_charset']=='UTF-16LE' else 'ascii';body=html.encode(codec)
            elif path.startswith('/receipt/'):
                content_type=self.headers.get('Content-Type','');raw=self.rfile.read(int(self.headers.get('Content-Length','0')));boundary=content_type.partition('boundary=')[2]
                if boundary:raw=raw.replace(boundary.encode(),b'BOUNDARY');content_type=content_type.partition('boundary=')[0]+'boundary=BOUNDARY'
                hits[path]=dict(method=self.command,query=urllib.parse.urlsplit(self.path).query,content_type=content_type,body_hex=raw.hex(),origin=self.headers.get('Origin'));body=b'<!doctype html><p id=done>OK</p>';mime='text/html;charset=utf-8'
            else:body=b'';mime='text/plain'
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe()
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    try:
        client.initialize()
        for i,case in enumerate(corpus):
            script='document.getElementById("f").addEventListener("formdata",e=>{'+case['script']+'e.formData.append("seen",e.formData.get("_charset_"))});document.getElementById("q").value='+json.dumps(case['value'])+';'
            if case.get('poison'):script+='Object.defineProperty(document,"characterSet",{get(){return "UTF-8"}});Object.defineProperty(document,"charset",{get(){return "UTF-8"}});'
            samples={}
            for engine in ['rook','chrome']:
                url=origin+'/case/'+engine+'/'+str(i);receipt='/receipt/'+engine+'/'+str(i)
                if engine=='rook':
                    sid=tool('session_create')['session']
                    try:
                        tool('navigate',session=sid,url=url);pre=json.loads(tool('evaluate',session=sid,source='JSON.stringify([document.characterSet,new FormData(document.getElementById("f")).get("_charset_")])')['page']['result']);tool('evaluate',session=sid,source=script+'document.getElementById("go").click()');samples[engine]=dict(before=pre,wire=hits.get(receipt))
                    except Exception as error:samples[engine]={'error':str(error)}
                    finally:tool('session_close',session=sid);sid=None
                else:
                    cs,context=chrome.create('');chrome.call('Page.navigate',dict(url=url),cs)
                    for _ in range(200):
                        if chrome.evaluate(cs,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
                        time.sleep(.01)
                    else:raise RuntimeError('Chrome form document deadline')
                    pre=chrome.evaluate(cs,'[document.characterSet,new FormData(document.getElementById("f")).get("_charset_")]');chrome.evaluate(cs,script+'document.getElementById("go").click()')
                    for _ in range(200):
                        if receipt in hits:break
                        time.sleep(.01)
                    else:raise RuntimeError('Chrome form receipt deadline')
                    samples[engine]=dict(before=pre,wire=hits[receipt]);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
            row=dict(name=case['name'],**samples,correct=samples['rook']==samples['chrome']);rows.append(row);print(row['name'],row['correct'],flush=True)
    finally:
        if sid:tool('session_close',session=sid)
        client.close()
        if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
        chrome.close();server.shutdown();server.server_close();thread.join();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned actual scalar GET/POST query, body and Origin bytes with random multipart boundary normalized; selected charset and formdata callbacks, no files or full form conformance/performance claim',input_sha256=before,inputs_unchanged=before==pins(),chrome_version=chrome.version,requests=hits,results=rows),ensure_ascii=False,indent=2)+'\n')
    require(before==pins(),'Encoding form input drift');require(len(rows)==len(corpus) and all(r['correct'] for r in rows),'Form byte mismatch; inspect '+str(output));print({'checks':len(rows)},flush=True)
if __name__=='__main__':main()
