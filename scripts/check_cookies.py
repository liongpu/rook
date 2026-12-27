#!/usr/bin/env python3
"""Owned real HTTP cookie DOM/transport/CORS contracts against private Chrome."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading,time,urllib.parse
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def cases():
 out=[]
 def add(name,source,want,seeds=(),chrome=None,note=None):
  row=dict(name=name,source=source,expected=want,seeds=list(seeds))
  if chrome is not None:row.update(expected_chrome=chrome,reference_note=note)
  out.append(row)
 add('empty-private-bridge','return [document.cookie,typeof __rook_cookie,Object.getOwnPropertyDescriptor(Document.prototype,"cookie").enumerable]',['','undefined',True])
 add('basic-DOM-set','document.cookie="a=one; Path=/";document.cookie="b=two; Path=/";return document.cookie.split("; ").sort()',['a=one','b=two'])
 add('overwrite-and-delete','document.cookie="a=one; Path=/";document.cookie="a=two; Path=/";const a=document.cookie;document.cookie="a=; Max-Age=0; Path=/";return [a,document.cookie]',['a=two',''])
 add('server-HttpOnly-filter','const r=await fetch("/echo");const d=await r.json();return [document.cookie,d.cookie,r.headers.get("set-cookie")]',['visible=yes','secret=server; visible=yes',None],['secret=server; HttpOnly; Path=/','visible=yes; Path=/'])
 add('DOM-cannot-overwrite-HttpOnly','document.cookie="secret=forged; Path=/";document.cookie="secret=; Max-Age=0; Path=/";return [document.cookie,(await (await fetch("/echo")).json()).cookie]',['','secret=server'],['secret=server; HttpOnly; Path=/'])
 add('DOM-cannot-create-HttpOnly','document.cookie="hidden=bad; HttpOnly; Path=/";return [document.cookie,(await (await fetch("/echo")).json()).cookie]',['',None])
 add('domain-mismatch-rejected','document.cookie="bad=1; Domain=evil.example; Path=/";return document.cookie','')
 add('domain-IP-matches-host','document.cookie="wide=1; Domain=127.0.0.1; Path=/";return document.cookie','wide=1')
 add('host-only-and-domain-identities','document.cookie="a=host; Path=/";document.cookie="a=domain; Domain=127.0.0.1; Path=/";return document.cookie.split("; ").sort()',['a=domain'])
 add('default-path-and-boundary','return [document.cookie.split("; ").sort(),(await(await fetch("/echo")).json()).cookie,(await(await fetch("echo")).json()).cookie]',[['local=L','root=R'],'root=R','local=L; root=R'],['root=R; Path=/','local=L'])
 add('path-sibling-excluded','document.cookie="x=hidden; Path=/sibling";document.cookie="y=visible; Path=/";return document.cookie','y=visible')
 add('longer-path-before-root','return (await(await fetch("echo")).json()).cookie','a=local; a=root',['a=root; Path=/','a=local'])
 add('expires-past','document.cookie="gone=v; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/";return document.cookie','')
 add('max-age-wins','document.cookie="gone=v; Max-Age=0; Expires=Tue, 01 Jan 2030 00:00:00 GMT; Path=/";return document.cookie','')
 add('invalid-max-age-is-ignored','document.cookie="a=v; Max-Age=bad; Path=/";return document.cookie','a=v')
 add('duplicate-domain-last-wins','document.cookie="a=v; Domain=evil.example; Domain=127.0.0.1; Path=/";return document.cookie','a=v')
 add('secure-loopback-context','document.cookie="s=v; Secure; SameSite=None; Path=/";return [document.cookie,(await(await fetch("/echo")).json()).cookie]',['s=v','s=v'])
 add('SameSite-None-needs-Secure','document.cookie="bad=v; SameSite=None; Path=/";return document.cookie','')
 add('secure-prefix','document.cookie="__Secure-bad=1; Path=/";document.cookie="__Secure-good=1; Secure; Path=/";return document.cookie','__Secure-good=1')
 add('host-prefix-IP-Domain-is-host-only','document.cookie="__Host-bad=1; Secure; Domain=127.0.0.1; Path=/";document.cookie="__Host-good=1; Secure; Path=/";return document.cookie','__Host-bad=1; __Host-good=1')
 add('host-prefix-path-required','document.cookie="__Host-bad=1; Secure";document.cookie="__Host-alsoBad=1; Secure; Path=/sub";return document.cookie','')
 add('http-prefix-server-only','document.cookie="__Http-bad=1; Secure; Path=/";document.cookie="__Http-alsoBad=1; Secure; HttpOnly; Path=/";return document.cookie','')
 add('prefix-empty-name-protection','document.cookie="=__Secure-forged=1; Path=/";document.cookie="=__Host-forged=1; Path=/";return document.cookie','')
 add('quoted-value','document.cookie=\'quoted="value"; Path=/\';return document.cookie','quoted="value"')
 add('UTF8-DOM-cookie','document.cookie="u=é; Path=/";return [document.cookie,(await(await fetch("/echo")).json()).cookie]',['u=é','u=Ã©'])
 add('surrogate-DOM-cookie',r'document.cookie="u=\ud800; Path=/";return document.cookie','u=\ufffd',chrome='',note='Rook UTF-8 encodes with scalar replacement; measured Chrome159 returns empty for the lone-surrogate setter. Explicit nonshared reference difference.')
 add('server-non-UTF8-octets','return [document.cookie,(await(await fetch("/echo")).json()).cookie]',['u=\ufffd','u=é'],['u=é; Path=/'],chrome=['','u=é'],note='Rook decodes the non-HTTP cookie string with UTF-8 replacement per HTML; measured Chrome159 hides this invalid-UTF8 cookie from its getter while still sending the raw HTTP octet. Explicit nonshared reference difference.')
 add('nameless-cookie','document.cookie="plain; Path=/";return document.cookie','plain')
 add('NUL-and-line-controls-rejected',r'document.cookie="bad=a\0b; Path=/";document.cookie="other=a\nb; Path=/";return document.cookie','')
 add('DOMString-reentrancy','document.cookie={toString(){document.cookie="inner=1; Path=/";return "outer=1; Path=/"}};return document.cookie.split("; ").sort()',['inner=1','outer=1'])
 add('symbol-and-receiver-brands','const d=Object.getOwnPropertyDescriptor(Document.prototype,"cookie"),r=[];for(const f of [()=>document.cookie=Symbol(),()=>d.get.call({}),()=>d.set.call(document.body,"a=b")])try{f();r.push("ok")}catch(e){r.push(e.name)}return r',['TypeError']*3)
 add('DOM-override-does-not-change-native-send','document.cookie="real=1; Path=/";Object.defineProperty(document,"cookie",{get:()=>"forged"});return [document.cookie,(await(await fetch("/echo")).json()).cookie]',['forged','real=1'])
 add('same-origin-credentials-omit','const r=await fetch("/echo?set=new%3D1%3B%20Path%3D%2F",{credentials:"omit"});return [(await r.json()).cookie,document.cookie]',[None,'old=1'],['old=1; Path=/'])
 add('same-origin-credentials-include','const r=await fetch("/echo?set=new%3D1%3B%20Path%3D%2F",{credentials:"include"});return [(await r.json()).cookie,document.cookie.split("; ").sort()]',['old=1',['new=1','old=1']],['old=1; Path=/'])
 add('cross-origin-default-omit','const r=await fetch($CROSS+"/echo?cors=exact&set=new%3D1%3B%20Path%3D%2F");return [(await r.json()).cookie,document.cookie]',[None,'old=1'],['old=1; Path=/'])
 add('cross-origin-include-exact','const r=await fetch($CROSS+"/echo?cors=exact",{credentials:"include"});return [r.type,(await r.json()).cookie]',['cors','old=1'],['old=1; Path=/'])
 add('cross-origin-include-wildcard-rejected','try{await fetch($CROSS+"/echo?cors=wild",{credentials:"include"});return "allowed"}catch(e){return e.name}','TypeError',['old=1; Path=/'])
 add('cross-origin-include-ACAC-required','try{await fetch($CROSS+"/echo?cors=missing-creds",{credentials:"include"});return "allowed"}catch(e){return e.name}','TypeError',['old=1; Path=/'])
 add('credentialed-expose-wildcard-is-literal','const r=await fetch($CROSS+"/echo?cors=exact&expose=wild",{credentials:"include"});return [r.headers.get("x-private"),r.headers.get("set-cookie")]',[None,None])
 add('credentialed-preflight-no-cookie','const r=await fetch($CROSS+"/echo?cors=exact",{method:"POST",headers:{"X-Owned":"yes"},body:"body",credentials:"include"});const d=await r.json();return [d.cookie,d.method,d.preflight_cookie]',['old=1','POST',None],['old=1; Path=/'])
 add('credentialed-preflight-wild-header-rejected','try{await fetch($CROSS+"/echo?cors=exact&allow=wild",{method:"POST",headers:{"X-Owned":"yes"},body:"body",credentials:"include"});return "allowed"}catch(e){return e.name}','TypeError')
 add('failed-CORS-still-processes-eligible-Set-Cookie','try{await fetch($CROSS+"/echo?cors=wild&set=side%3Deffect%3B%20Path%3D%2F",{credentials:"include"})}catch{}return document.cookie','side=effect')
 add('RPC-does-not-deadlock-async-deliveries','document.cookie="rpc=works; Path=/";const pending=Array.from({length:16},()=>fetch("/echo").then(r=>r.json()));for(let i=0;i<16;i++)if(!document.cookie.includes("rpc=works"))throw Error("stale");const all=await Promise.all(pending);return [all.length,all.every(x=>x.cookie==="rpc=works")]',[16,True])
 return out

def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/cookies-correctness.json');corpus=cases();rows=[];hits=[];servers=[];threads=[];preflight={}
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_OPTIONS(self):self.handle_owned()
  def do_POST(self):self.handle_owned()
  def do_GET(self):self.handle_owned()
  def handle_owned(self):
   p=urllib.parse.urlsplit(self.path);q=urllib.parse.parse_qs(p.query);cookie=self.headers.get('Cookie');mark=self.headers.get('Origin');hits.append(dict(port=self.server.server_port,path=self.path,method=self.command,cookie=cookie,origin=mark));self.rfile.read(int(self.headers.get('Content-Length','0')))
   if self.command=='OPTIONS':preflight[(self.server.server_port,self.path)]=cookie
   self.send_response(200);mode=q.get('cors',[''])[0]
   if mode:self.send_header('Access-Control-Allow-Origin','*' if mode=='wild' else mark or 'null')
   if mode!='missing-creds':self.send_header('Access-Control-Allow-Credentials','true')
   self.send_header('Access-Control-Allow-Methods','GET, POST, PUT');self.send_header('Access-Control-Allow-Headers','*' if q.get('allow')==['wild'] else self.headers.get('Access-Control-Request-Headers','X-Owned'));self.send_header('Access-Control-Max-Age','600');self.send_header('Access-Control-Expose-Headers','*' if q.get('expose')==['wild'] else 'X-Public');self.send_header('X-Private','hidden')
   if q.get('set') and self.command!='OPTIONS':self.send_header('Set-Cookie',q['set'][0])
   if p.path.endswith('/echo'):
    body=json.dumps(dict(cookie=cookie,method=self.command,preflight_cookie=preflight.get((self.server.server_port,self.path)))).encode();mime='application/json'
   else:
    index=int(p.path.split('/')[1].removeprefix('case-')) if p.path.startswith('/case-') else None
    if index is not None:
     for seed in corpus[index]['seeds']:self.send_header('Set-Cookie',seed)
    body=b'<!doctype html><p id=out>Owned cookies</p>';mime='text/html'
   self.send_header('Content-Type',mime);self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 for _ in range(2):
  s=ThreadingHTTPServer(('127.0.0.1',0),Handler);t=threading.Thread(target=s.serve_forever,daemon=True);t.start();servers.append(s);threads.append(t)
 origins=[f'http://127.0.0.1:{s.server_port}' for s in servers];c=ChromePipe();client=McpClient([str(binary),'mcp',*[x for origin in origins for x in ['--allow-loopback-origin',origin]]]);ctx=None;sid=None
 paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize()
  for i,case in enumerate(corpus):
   sid=tool('session_create')['session'];url=origins[0]+f'/case-{i}/';tool('navigate',session=sid,url=url);s,ctx=c.create('');c.call('Page.navigate',dict(url=url),s)
   for _ in range(100):
    if c.evaluate(s,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
    time.sleep(.02)
   else:raise RuntimeError('Chrome owned cookie navigation timeout')
   source=case['source'].replace('$CROSS',json.dumps(origins[1]));source='(async()=>{'+source+'})()'
   try:
    tool('evaluate',session=sid,source=source+'.then(v=>{globalThis.cookieAnswer=JSON.stringify(v);document.body.setAttribute("data-done","")}).catch(e=>{globalThis.cookieAnswer=JSON.stringify({exception:String(e)});document.body.setAttribute("data-done","")})');ready=tool('wait',session=sid,selector='[data-done]',timeout_ms=2000);assert ready['condition_met'];a=json.loads(tool('evaluate',session=sid,source='cookieAnswer')['page']['result'])
   except Exception as e:a={'exception':str(e)}
   try:b=json.loads(c.evaluate(s,'(async()=>JSON.stringify(await '+source+'))()'))
   except Exception as e:b={'exception':str(e)}
   want=case.get('expected_chrome',case['expected']);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],expected_chrome=want,reference_note=case.get('reference_note'),shared_expectation=case['expected']==want,correct=a==case['expected'] and b==want);rows.append(row);print(json.dumps(row),flush=True);tool('session_close',session=sid);sid=None;c.call('Target.disposeBrowserContext',dict(browserContextId=ctx));ctx=None
 finally:
  client.close()
  if ctx:c.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  c.close()
  for s in servers:s.shutdown();s.server_close()
  for t in threads:t.join()
 assert before==pins();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual owned HTTP document.cookie and cookie-aware navigation/Fetch, HttpOnly/domain/path/prefix/expiry and credentialed CORS/preflight/wildcard/async RPC contracts against independent disposable Chrome contexts. No public mutating request, durable profiles/full frames/third-party privacy configuration/WPT/security audit or browser parity claim.',input_sha256=before,inputs_unchanged=True,chrome=c.version,chrome_returncode=c.proc.returncode,corpus=corpus,results=rows,HTTP_requests=hits),indent=2)+'\n');assert all(r['correct'] for r in rows) and c.proc.returncode==0
if __name__=='__main__':main()
