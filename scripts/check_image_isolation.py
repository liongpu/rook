#!/usr/bin/env python3
"""Actual image broker, bounded decoder, lifecycle/refs/realm and passive pixel authority probes."""
import datetime,gzip,hashlib,json,struct,sys,threading,time,zlib
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
from svg_preview import decode_preview
ROOT=Path(__file__).resolve().parents[1]
def chunk(k,d):return struct.pack('>I',len(d))+k+d+struct.pack('>I',zlib.crc32(k+d)&0xffffffff)
def png(w,h,header_only=False):
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(b'' if header_only else (b'\0'+b'\xff\x80\x20\xff'*w)*h))+chunk(b'IEND',b'')
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();fixture=ROOT/'benchmarks/fixtures/images/checker.png';portrait=ROOT/'benchmarks/fixtures/images/portrait.png';paths=[Path(__file__),ROOT/'scripts/mcp_client.py',ROOT/'scripts/svg_preview.py',binary,binary.parent/'rook-worker',fixture,portrait];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];hits=[];gate=threading.Event();started=threading.Event();large=png(1024,1024);body=fixture.read_bytes();otherbody=portrait.read_bytes()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*a):pass
        def do_GET(self):
            route=self.path.split('?',1)[0];hits.append((self.server.server_port,self.path,self.headers.get('Cookie'),self.headers.get('Origin')));data=body;mime='image/png';headers={};status=200
            if route=='/slow.png':started.set();gate.wait(2)
            if route=='/portrait.png':data=otherbody
            if route=='/broken.png':data=b'owned-invalid'
            if route=='/wrong-mime':mime='text/html'
            if route=='/wrong-signature':mime='image/jpeg'
            if route=='/svg':mime='image/svg+xml';data=b'<svg onload="owned()"/>'
            if route=='/large':data=b'x'*(192*1024+1)
            if route=='/gzip-large':data=gzip.compress(b'x'*(192*1024+1));headers['Content-Encoding']='gzip'
            if route=='/wide.png':data=png(4097,1,True)
            if route=='/pixels.png':data=png(4096,1024,True)
            if route=='/rgba.png':data=large
            if route=='/padded.png':data=body+b'\0'*(190*1024-len(body))
            if route=='/wild':headers['Access-Control-Allow-Origin']='*'
            if route in ['/echo','/redirect']:
                headers['Access-Control-Allow-Origin']=self.headers.get('Origin','null');headers['Access-Control-Allow-Credentials']='true'
            if route in ['/corp','/corp-cors']:headers['Cross-Origin-Resource-Policy']='same-origin'
            if route=='/corp-cors':headers['Access-Control-Allow-Origin']='*'
            if route=='/private-redirect':status=302;headers['Location']='http://169.254.169.254/latest/meta-data/'
            if route=='/redirect':status=302;headers['Location']=a+'/echo'
            if route=='/policy.html':mime='text/html';data=b'<img src="a.png">';headers['Content-Security-Policy']="default-src 'none'"
            if route=='/missing':status=404
            self.send_response(status);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)))
            for k,v in headers.items():self.send_header(k,v)
            self.end_headers()
            try:self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(3)];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for t in threads:t.start()
    a,b,c=[f'http://127.0.0.1:{s.server_port}' for s in servers];client=McpClient([str(binary),'mcp','--allow-loopback-origin',a,'--allow-loopback-origin',b])
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def load(html='<p id=x>Fresh</p>',session=None,url=None):return tool('load',session=session or sid,url=url or a+'/',html=html)
    def evaluate(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
    def js(source):return json.loads(evaluate('JSON.stringify((()=>{'+source+'})())'))
    def check(name,ok,actual=None):rows.append(dict(name=name,correct=bool(ok),actual=actual));print(name,bool(ok),flush=True);assert ok,rows[-1]
    def recover(name):load();check(name+'-fresh-document-recovery',evaluate('typeof im')=='undefined')
    def image(url,attrs='',ok=True):
        r=load('<img id=im src="'+url+'" '+attrs+'>');state=js('const i=document.getElementById("im");return [i.complete,i.naturalWidth,i.naturalHeight]');check('broker-'+url.rsplit('/',1)[-1]+'-'+attrs,state==([True,40,24] if ok else [True,0,0]),r['page']['warnings']);return r
    try:
        client.initialize();sid=tool('session_create')['session']
        for url,attrs,ok in [(a+'/a.png','',True),(b+'/a.png','',True),(b+'/a.png','crossorigin',False),(b+'/wild','crossorigin',True),(b+'/wild','crossorigin=use-credentials',False),(b+'/echo','crossorigin=use-credentials',True),(b+'/corp','',False),(b+'/corp-cors','crossorigin',True),(b+'/redirect','crossorigin',True),(c+'/denied.png','',False),('file:///owned-not-authorized','',False),('data:image/png;base64,AAAA','',False)]:image(url,attrs,ok)
        check('redirect-CORS-Origin-tainted',any(port==servers[0].server_port and path=='/echo' and origin=='null' for port,path,_,origin in hits))
        for path in ['broken.png','wrong-mime','wrong-signature','svg','large','gzip-large','wide.png','pixels.png','private-redirect','missing']:image(a+'/'+path,ok=False)
        start=len(hits);load('<img src="'+a+'/a.png">',url='https://127.0.0.1/');check('mixed-content-image-has-no-network',len(hits)==start)
        start=len(hits);tool('navigate',session=sid,url=a+'/policy.html');check('header-CSP-conservatively-denies-image-before-network',hits[start:]==[(servers[0].server_port,'/policy.html',None,None)])
        start=len(hits);load('<template><img src="/inert.png"></template>');check('template-image-inert',len(hits)==start)
        evaluate('document.body.appendChild(document.querySelector("template").content)');tool('wait',session=sid,selector='img',timeout_ms=1000);time.sleep(.05);check('template-image-loads-after-fragment-insertion',any(path=='/inert.png' for _,path,_,_ in hits[start:]))
        load('<img id=im src=a.png>');evaluate('globalThis.done=false;document.getElementById("im").decode().then(()=>done=true)');check('decode-loaded-native-pixels-Promise',evaluate('String(done)')=='true')
        check('forged-image-receiver-is-rejected',js('let n=0;for(const f of [()=>Object.getOwnPropertyDescriptor(HTMLImageElement.prototype,"naturalWidth").get.call({}),()=>HTMLImageElement.prototype.decode.call(Object.create(HTMLImageElement.prototype))]){try{f()}catch(e){if(e instanceof TypeError)n++}}return n')==2)
        load('<img id=im src=broken.png onerror="globalThis.failed=true">');evaluate('globalThis.rejection="";document.getElementById("im").decode().catch(e=>rejection=e.name)');check('error-event-and-decode-EncodingError',js('return [failed,rejection]')==[True,'EncodingError'])
        load('<img id=im src=a.png>');svg=decode_preview(tool('render_svg',session=sid)['page']['result']);check('native-decoded-PNG-is-embedded-without-external-IO','<image ' in svg and 'data:image/png;base64,' in svg and a not in svg)
        evaluate('Object.defineProperty(HTMLImageElement.prototype,"naturalWidth",{get(){return 999},configurable:true});HTMLImageElement.prototype.decode=()=>Promise.resolve();Element.prototype.getBoundingClientRect=()=>({width:999});globalThis.JSON.stringify=()=>"forged"');check('trusted-native-image-render-bypasses-page-overrides',decode_preview(tool('render_svg',session=sid)['page']['result'])==svg and evaluate('document.getElementById("im").naturalWidth')=='999')
        other=tool('session_create')['session'];load('<img id=im src=portrait.png>',other);check('image-raster-state-is-session-local',evaluate('document.getElementById("im").naturalWidth',other)=='24' and '<image ' in decode_preview(tool('render_svg',session=other)['page']['result']));tool('session_close',session=other)
        for mode in ['navigation','source','late-policy','stale-ref']:
            gate.clear();started.clear();load('<img id=im><button id=x>Owned</button>');r=tool('evaluate',session=sid,source='globalThis.im=document.getElementById("im");globalThis.trace=[];im.onload=()=>trace.push(im.naturalWidth);im.src="slow.png";im.decode().then(()=>trace.push("decoded"),e=>trace.push(e.name))');check(mode+'-delayed-image-started',started.wait(1));old=next(n['ref'] for n in r['page']['snapshot']['nodes'] if n['attributes'].get('id')=='x');revision=r['page']['dom_revision']
            if mode=='navigation':load()
            elif mode=='source':evaluate('im.src="portrait.png"')
            elif mode=='late-policy':evaluate('const m=document.createElement("meta");m.setAttribute("http-equiv","Content-Security-Policy");m.setAttribute("content","default-src none");document.head.appendChild(m)')
            gate.set();time.sleep(.12)
            if mode=='navigation':check('old-image-does-not-cross-document',evaluate('typeof im')=='undefined' and '<image ' not in decode_preview(tool('render_svg',session=sid)['page']['result']))
            elif mode=='source':check('obsolete-src-does-not-overwrite-new-pixels-and-rejects-old-decode',js('return [im.complete,im.naturalWidth,trace.includes("EncodingError"),trace.includes(40)]')==[True,24,True,False])
            elif mode=='late-policy':check('late-CSP-revokes-native-image-state',js('return [im.complete,im.naturalWidth,trace.includes("decoded")]')==[True,0,False])
            else:
                stale=False
                try:tool('click',session=sid,ref=old)
                except Exception as error:stale=any(s in str(error).lower() for s in ['stale','revision','changed'])
                check('async-image-completion-expires-native-AI-ref',stale);check('async-image-completion-advances-native-revision',tool('snapshot',session=sid)['page']['dom_revision']>revision)
        for name,source,expected in [('resource-credit','for(let i=0;i<33;i++){const im=new Image();im.src="a.png?i="+i}','image resource budget exceeded'),('version-credit','const im=new Image();im.src="a.png";im.complete;im.src="";im.complete;for(let i=0;i<129;i++){im.crossOrigin=i%2?"anonymous":"use-credentials";im.complete}','image version budget exceeded'),('decode-promise','const im=new Image();for(let i=0;i<129;i++)im.decode().catch(e=>globalThis.reason=e.name)','QuotaExceededError')]:
            load();failed=False;diagnostic=''
            try:
                evaluate(source)
                if name=='decode-promise':failed=evaluate('reason')==expected
            except Exception as error:diagnostic=str(error);failed=expected in diagnostic
            check(name+'-specific-rejection',failed,diagnostic);recover(name)
        r=load(''.join('<img src="rgba.png?i='+str(i)+'">' for i in range(9)));state=js('return [...document.querySelectorAll("img")].map(i=>i.naturalWidth)');check('document-decoded-lifetime-budget-before-pixel-allocation',state.count(1024)==8 and state.count(0)==1 and 'image pixel/dimension budget' in str(r['page']['warnings']),state)
        r=load(''.join('<img src="padded.png?i='+str(i)+'">' for i in range(12)));state=js('return [...document.querySelectorAll("img")].filter(i=>i.naturalWidth===40).length');check('independent-broker-document-encoded-byte-budget',state==10 and 'broker image body budget exceeded' in str(r['page']['warnings']),[state,r['page']['warnings']]);recover('image-lifetime-budgets')
        check('image-requests-send-no-ambient-cookies',all(cookie is None for _,_,cookie,_ in hits));tool('session_close',session=sid)
    finally:
        gate.set();client.close()
        for s in servers:s.shutdown();s.server_close()
        for t in threads:t.join(3)
    assert pins()==before
    (ROOT/'reports/latest/image-isolation.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned real typed image broker/decoder/lifecycle/refs/quota/session and passive PNG authority probes; no independent audit, sustained fuzz, hard RSS/CPU or full HTML image semantics',input_sha256=before,inputs_unchanged=True,actual_http_responses=hits,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
