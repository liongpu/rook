#!/usr/bin/env python3
"""Actual fixture GET/POST, encoding/redirect capture and native policy checks."""
import datetime,hashlib,html,json,sys,threading,time
from email.parser import BytesParser
from email.policy import default
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qsl,urlsplit
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient,McpToolError
ROOT=Path(__file__).resolve().parents[1]
EXPECTED=[['q','Phúc 😀 &+='],['h','secret'],['a','1'],['a','2'],['t','A\r\nB\r\nC'],['s','two'],['c','on'],['go','yes']]

def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();rows=[];hits=[];lock=threading.Lock()
    paths=[Path(__file__),ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    def inputs():return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=inputs()
    def check(name,actual,expected=True,engine='rook'):
        row={'engine':engine,'name':name,'actual':actual,'expected':expected,'correct':actual==expected};rows.append(row)
        if not row['correct']:raise AssertionError(row)
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def send(self,status,body=b'',**headers):
            self.send_response(status);self.send_header('Content-Length',str(len(body)))
            for k,v in headers.items():self.send_header(k.replace('_','-'),v)
            self.end_headers();self.wfile.write(body)
        def handle_request(self):
            length=int(self.headers.get('Content-Length','0'))
            if length>256*1024:raise RuntimeError('Fixture input bound')
            body=self.rfile.read(length);u=urlsplit(self.path)
            with lock:hits.append({'method':self.command,'path':self.path,'body':body.decode(),'origin':self.headers.get('Origin'),'content_type':self.headers.get('Content-Type')})
            if u.path.startswith('/start/'):
                _,_,engine,kind=u.path.split('/')
                method='get' if kind=='get' else 'post';enctype='text/plain' if kind=='plain' else 'multipart/form-data' if kind=='multipart' else 'application/x-www-form-urlencoded'
                action=f'/sink/{engine}/{kind}?old=discarded#keep'
                if kind.startswith('r'):action=f'/redirect/{kind[1:]}/{engine}'
                if kind=='cross':action='/redirect-cross/'+engine
                if kind=='cross-initial':action=other+'/sink/'+engine+'/initial'
                markup=f'''<form id=f action="{action}" method={method} enctype="{enctype}"><input id=q name=q value=initial><input type=hidden name=h value=secret><input name=a value=1><input name=a value=2><textarea id=t name=t>old</textarea><select id=s name=s><option value=one>One</option><option value=two>Two</option></select><input id=c type=checkbox name=c><button id=go name=go value=yes>Go</button></form>'''
                self.send(200,markup.encode(),Content_Type='text/html;charset=utf-8');return
            if u.path=='/private-redirect':
                self.send(307,Location='http://169.254.169.254/latest/meta-data/');return
            if u.path.startswith('/redirect-cross/'):
                self.send(307,Location=other+'/sink/'+u.path.split('/')[-1]+'/cross');return
            if u.path.startswith('/redirect/'):
                _,_,code,engine=u.path.split('/');self.send(int(code),Location='/sink/'+engine+'/final');return
            if u.path.startswith('/sink/'):
                ct=self.headers.get('Content-Type','');pairs=[]
                if self.command=='GET':pairs=[list(p) for p in parse_qsl(u.query,keep_blank_values=True)]
                elif ct.startswith('application/x-www-form-urlencoded'):pairs=[list(p) for p in parse_qsl(body.decode(),keep_blank_values=True)]
                elif ct.startswith('text/plain'):pairs=body.decode()
                elif ct.startswith('multipart/form-data'):
                    message=BytesParser(policy=default).parsebytes(('Content-Type: '+ct+'\r\nMIME-Version: 1.0\r\n\r\n').encode()+body)
                    pairs=[[part.get_param('name',header='content-disposition'),part.get_payload(decode=True).decode()] for part in message.iter_parts()]
                payload={'method':self.command,'pairs':pairs,'origin':self.headers.get('Origin'),'content_type':ct.split(';')[0]}
                self.send(200,('<pre id=done>'+html.escape(json.dumps(payload,ensure_ascii=False))+'</pre>').encode(),Content_Type='text/html;charset=utf-8');return
            self.send(404,b'Not Found',Content_Type='text/plain')
        do_GET=handle_request;do_POST=handle_request
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);second=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    origin=f'http://127.0.0.1:{server.server_port}';other=f'http://127.0.0.1:{second.server_port}'
    threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in [server,second]]
    for t in threads:t.start()
    client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin,'--allow-loopback-origin',other]);chrome=None
    def tool(name,**p):return json.loads(client.tool('rook_'+name,p))
    def ref(p,name):return next(n['ref'] for n in p['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
    def reject(name,fragment,fn):
        try:fn()
        except McpToolError as error:check(name,fragment in str(error))
        else:raise AssertionError(name+' was allowed')
    def chrome_wait(session,expression):
        deadline=time.monotonic()+10
        while time.monotonic()<deadline:
            try:
                value=chrome.evaluate(session,expression)
                if value:return value
            except RuntimeError:pass
            time.sleep(.01)
        raise TimeoutError('Chrome fixture readiness')
    try:
        client.initialize();s=tool('session_create')['session'];chrome=ChromePipe()
        for kind in ['get','post','plain','multipart','r301','r302','r303','r307','r308','cross','cross-initial']:
            for engine in ['rook','chrome']:
                context=None
                try:
                    start=origin+'/start/'+engine+'/'+kind
                    if engine=='rook':
                        p=tool('navigate',session=s,url=start)
                        p=tool('fill',session=s,ref=ref(p,'q'),value='Phúc 😀 &+=');p=tool('fill',session=s,ref=ref(p,'t'),value='A\rB\nC')
                        p=tool('evaluate',session=s,source='document.getElementById("s").selectedIndex=1')
                        p=tool('click',session=s,ref=ref(p,'c'));tool('click',session=s,ref=ref(p,'go'))
                        actual=json.loads(json.loads(tool('extract',session=s,selector='#done')['page']['result'])[0])
                    else:
                        target,context=chrome.create('');chrome.call('Page.navigate',{'url':start},target)
                        chrome_wait(target,'document.getElementById("go")!==null')
                        chrome.evaluate(target,'document.getElementById("q").value="Phúc 😀 &+=";document.getElementById("t").value="A\\rB\\nC";document.getElementById("s").selectedIndex=1;document.getElementById("c").click();document.getElementById("go").click();true')
                        actual=json.loads(chrome_wait(target,'document.getElementById("done")?.textContent'))
                    get=kind=='get' or kind in ['r301','r302','r303']
                    pairs=[] if kind in ['r301','r302','r303'] else ''.join(k+'='+v+'\r\n' for k,v in EXPECTED) if kind=='plain' else EXPECTED
                    expected={'method':'GET' if get else 'POST','pairs':pairs,'origin':None if get else 'null' if kind=='cross' else origin,'content_type':'' if get else 'text/plain' if kind=='plain' else 'multipart/form-data' if kind=='multipart' else 'application/x-www-form-urlencoded'}
                    check('actual-navigation-'+kind,actual,expected,engine)
                finally:
                    if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
        # Negative checks use actual broker/ref/realm state, never a mock send.
        base='<form id=f action="/sink/rook/policy" method=post><input id=q name=q value=yes><button id=go>Go</button></form>'
        for event in ['submit','formdata','click']:
            script='document.getElementById("'+('go' if event=='click' else 'f')+'").addEventListener("'+event+'",e=>{'+('e.preventDefault()' if event!='formdata' else 'document.getElementById("f").remove()')+'})'
            p=tool('load',session=s,url=origin+'/',html=base+'<script>'+script+'</script>');count=len(hits);tool('click',session=s,ref=ref(p,'go'));check(event+'-cancellation-or-detach-no-request',len(hits),count)
        p=tool('load',session=s,url=origin+'/',html=base+'<script>document.getElementById("f").onformdata=e=>{e.formData.set("q","handler");e.formData.append("extra","yes")};</script>');tool('click',session=s,ref=ref(p,'go'))
        check('formdata-mutates-sent-body',json.loads(json.loads(tool('extract',session=s,selector='#done')['page']['result'])[0])['pairs'],[['q','handler'],['extra','yes']])
        p=tool('load',session=s,url=origin+'/',html=base.replace('/sink/rook/policy','http://169.254.169.254/latest/meta-data/'))
        reject('form-SSRF-blocked','non-public address',lambda:tool('click',session=s,ref=ref(p,'go')))
        reject('failed-form-resets-realm','before page actions',lambda:tool('snapshot',session=s))
        p=tool('load',session=s,url=origin+'/',html=base.replace('/sink/rook/policy','/private-redirect'))
        reject('POST-307-redirect-SSRF-blocked','non-public address',lambda:tool('click',session=s,ref=ref(p,'go')))
        p=tool('load',session=s,url='https://example.com/',html=base.replace('/sink/rook/policy',origin+'/sink/rook/downgrade'))
        reject('direct-HTTPS-form-downgrade','downgrade',lambda:tool('click',session=s,ref=ref(p,'go')))
        for label,markup,fragment in [('target',base.replace('method=post','method=post target=_blank'),'browsing contexts'),('file',base.replace('<input id=q','<input type=file id=q'),'file form entries')]:
            p=tool('load',session=s,url=origin+'/',html=markup);count=len(hits);reject('unsupported-'+label,fragment,lambda:tool('click',session=s,ref=ref(p,'go')));check('unsupported-'+label+'-no-request',len(hits),count)
        # Implicit submit and direct submit use distinct submitter/event rules.
        p=tool('load',session=s,url=origin+'/',html=base);tool('press_key',session=s,ref=ref(p,'q'),key='Enter');check('Enter-default-submit',json.loads(json.loads(tool('extract',session=s,selector='#done')['page']['result'])[0])['pairs'],[['q','yes']])
        p=tool('load',session=s,url=origin+'/',html=base+'<script>document.getElementById("q").required=true;document.getElementById("q").value="";document.getElementById("f").onsubmit=()=>{throw Error("direct submit must bypass submit event")}</script>')
        tool('evaluate',session=s,source='document.getElementById("f").submit()');check('direct-submit-bypasses-validation-and-submit-event',json.loads(json.loads(tool('extract',session=s,selector='#done')['page']['result'])[0])['pairs'],[['q','']])
        # Native state cannot be replaced by page fields or overridden DOM APIs.
        markup=base.replace('action="/sink/rook/policy"','action="/sink/rook/native"')+'''<script>
const f=document.getElementById('f'),q=document.getElementById('q'),b=document.getElementById('go');
Object.defineProperty(f,'action',{get(){return 'http://169.254.169.254/'}});
Object.defineProperty(f,'elements',{get(){throw Error('forged collection')}});
f.submit=()=>{throw Error('forged submit')};f.requestSubmit=()=>{throw Error('forged request')};
Object.defineProperty(b,'form',{get(){return null}});Object.defineProperty(b,'type',{get(){return 'button'}});
Object.defineProperty(q,'value',{get(){return 'forged'}});globalThis.FormData=()=>{throw Error('forged FormData')};globalThis.SubmitEvent=()=>{throw Error('forged SubmitEvent')};
Array.prototype.toJSON=()=>{throw Error('forged serialization')};JSON.stringify=()=>{throw Error('forged JSON')};
</script>'''
        p=tool('load',session=s,url=origin+'/',html=markup);tool('click',session=s,ref=ref(p,'go'))
        check('page-overrides-cannot-replace-native-form-send',json.loads(json.loads(tool('extract',session=s,selector='#done')['page']['result'])[0])['pairs'],[['q','yes']])
        p=tool('load',session=s,url=origin+'/',html=base+'<script>document.getElementById("f").onsubmit=()=>document.getElementById("go").setAttribute("form","different")</script>')
        count=len(hits);tool('click',session=s,ref=ref(p,'go'));check('submit-handler-owner-revalidation',len(hits),count)
        p=tool('load',session=s,url=origin+'/',html=base+'<script>document.getElementById("f").onformdata=e=>e.formData.append("over","😀".repeat(20000))</script>')
        count=len(hits);reject('formdata-native-bound-before-send','limit',lambda:tool('click',session=s,ref=ref(p,'go')));check('oversize-form-no-request',len(hits),count)
        p=tool('load',session=s,url=origin+'/',html=base+'<script>document.getElementById("f").onsubmit=()=>{while(true){}}</script>')
        reject('submit-handler-deadline','deadline',lambda:tool('click',session=s,ref=ref(p,'go')))
        tool('load',session=s,url=origin+'/',html=base);check('form-deadline-fresh-realm-recovers',tool('evaluate',session=s,source='21*2')['page']['result'],'42')
        # One native aggregate validation of 3,000 explicitly associated radios,
        # which must not recursively rescan owner/group state for every pair.
        stress='<form id=f></form><div hidden>'+''.join('<input name=g type=radio required form=f'+(' checked' if n==2999 else '')+'>' for n in range(3000))+'</div>'
        tool('load',session=s,url=origin+'/',html=stress)
        check('large-native-radio-validation',tool('evaluate',session=s,source='document.getElementById("f").checkValidity()')['page']['result'],'true')
        tool('session_close',session=s)
    finally:
        client.close()
        if chrome:chrome.close()
        for srv in [server,second]:srv.shutdown();srv.server_close()
        for t in threads:t.join()
    if before!=inputs():raise RuntimeError('Form navigation inputs changed')
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'local actual scalar form HTTP/redirect/default/policy captures; no public POST, cookies, files, CORS/security equivalence or performance claim','input_sha256':before,'inputs_unchanged':True,'chrome_version':chrome.version,'checks':len(rows),'requests':hits,'results':rows}
    output=Path(sys.argv[2]) if len(sys.argv)>2 else ROOT/'reports/latest/form-navigation.json'
    output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)},flush=True)
if __name__=='__main__':main()
