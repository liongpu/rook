#!/usr/bin/env python3
"""Actual native URL data/IO authority, parser policy, quotas and recovery."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
from mcp_client import McpClient
from reference_inputs import inputs,require
R=Path(__file__).resolve().parents[1]
def main():
 p=argparse.ArgumentParser();p.add_argument('rook');p.add_argument('--output',default='reports/latest/url-isolation.json');args=p.parse_args();binary=Path(args.rook).resolve();before=inputs(binary);rows=[];hits=[];other_hits=[];fatal=None;closed=None;signal=threading.Event()
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*_):pass
  def do_GET(self):self.respond()
  def do_POST(self):self.respond()
  def respond(self):
   body=self.rfile.read(int(self.headers.get('Content-Length','0'))).decode();path=urlsplit(self.path).path;row=dict(path=self.path,method=self.command,body=body,cookie=self.headers.get('Cookie'),content_type=self.headers.get('Content-Type'));hits.append(row)
   if path=='/signal':signal.set()
   if path.endswith('echo'):data=json.dumps(row).encode();mime='application/json'
   else:data=b'<!doctype html><title>URL authority</title><p id="out">Ready</p><button id="go">Go</button>';mime='text/html'
   self.send_response(200);self.send_header('Content-Type',mime+'; charset=utf-8');self.send_header('Content-Length',str(len(data)));self.send_header('Cache-Control','no-store')
   if path=='/start':self.send_header('Set-Cookie','private=secret; Path=/private/');self.send_header('Set-Cookie','hidden=secret; HttpOnly; Path=/')
   self.end_headers();self.wfile.write(data)
 class Other(BaseHTTPRequestHandler):
  def log_message(self,*_):pass
  def do_GET(self):other_hits.append(self.path);self.send_response(200);self.end_headers();self.wfile.write(b'forbidden')
 servers=[ThreadingHTTPServer(('127.0.0.1',0),cls) for cls in [Handler,Other]];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
 for t in threads:t.start()
 origin='http://127.0.0.1:'+str(servers[0].server_port);other='http://127.0.0.1:'+str(servers[1].server_port);c=McpClient([str(binary),'mcp','--allow-loopback-origin',origin])
 def tool(name,**params):return json.loads(c.tool('rook_'+name,params))
 def ev(source,session=None):return tool('evaluate',session=session or sid,source=source)['page']['result']
 def data(source,session=None):return json.loads(ev('JSON.stringify((()=>{'+source+'})())',session))
 def nav(session=None):return tool('navigate',session=session or sid,url=origin+'/start')
 def check(name,actual,expected=True):
  row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);require(row['correct'],row)
 def run(source):
  ev('document.body.removeAttribute("data-done");globalThis.urlProbe=null;(async()=>{'+source+'})().then(value=>{urlProbe=JSON.stringify(value);document.body.setAttribute("data-done","")}).catch(error=>{urlProbe=JSON.stringify({error:String(error)});document.body.setAttribute("data-done","")})');ready=tool('wait',session=sid,selector='[data-done]',timeout_ms=2000);require(ready['condition_met'],'URL async completion deadline');return json.loads(ev('urlProbe'))
 try:
  c.initialize();sid=tool('session_create')['session'];nav()
  check('objects-do-not-change-document-or-cookie-grant',data('const before=location.href;globalThis.u=new URL("/private/item?x=1",before);u.searchParams.append("a","2");return [location.href===before,document.URL===before,document.cookie,u.pathname];'),[True,True,'','/private/item'])
  check('data-only-unfetchable-schemes-create-no-requests',data('const before=location.href;return [new URL("file:///etc/passwd").protocol,new URL("data:text/plain,hi").pathname,new URL("javascript:1").protocol,location.href===before];'),['file:','text/plain,hi','javascript:',True]);check('no-implicit-object-IO',len(hits),1)
  reply=run('const target=new URL("echo",location.href);target.searchParams.set("term","two words +~");const p=target.searchParams;p.toString=()=>{throw Error("poison")};return await(await fetch(target,{method:"POST",body:p})).json()')
  check('native-Fetch-uses-URL-stringifier',reply['path'],'/echo?term=two+words+%2B%7E');check('native-Fetch-private-params-body',reply['body'],'term=two+words+%2B%7E');check('native-Fetch-form-content-type',reply['content_type'],'application/x-www-form-urlencoded;charset=UTF-8');check('HttpOnly-only-through-broker',reply['cookie'],'hidden=secret')
  denied=[other+'/no',other.replace('127.0.0.1','2130706433')+'/no',other.replace('127.0.0.1','0x7f000001')+'/no','http://169.254.169.254/latest/meta-data/','file:///etc/passwd','http://user:pass@127.0.0.1:'+str(servers[0].server_port)+'/echo']
  check('URL-objects-cannot-bypass-network-policy',run('const targets='+json.dumps(denied)+';const out=[];for(const value of targets){try{await fetch(new URL(value));out.push("allowed")}catch(e){out.push(e.name)}}return out;'),['TypeError']*len(denied));check('forbidden-owned-origin-received-no-HTTP',other_hits,[])
  canonical=run('return await(await fetch(new URL("'+origin.replace('127.0.0.1','2130706433')+'/echo"))).json()');check('canonical-authorized-loopback-alias-remains-allowed',canonical['path'],'/echo')
  nav()
  tool('load',session=sid,url=origin+'/synthetic',html='<p>Metadata</p>');check('synthetic-URL-remains-data-only',data('const u=new URL("/private/new",location.href);const out=[u.pathname];for(const f of [()=>document.cookie,()=>localStorage.getItem("secret")])try{f();out.push("allowed")}catch(e){out.push(e.name)}return out;'),['/private/new','SecurityError','SecurityError'])
  check('synthetic-Fetch-URL-does-not-create-cookie-grant',run('return await(await fetch(new URL("/private/echo",location.href),{credentials:"include"})).json()')['cookie'],None)
  nav();check('URL-rewrite-via-History-still-uses-broker',data('const u=new URL("/private/route",location.href);history.pushState(3,"",u);return [location.pathname,document.cookie,history.state];'),['/private/route','private=secret',3])
  nav();second=tool('session_create')['session'];nav(second);ev('localStorage.setItem("secret","A");document.cookie="mine=A"');check('URL-objects-do-not-share-session-state',data('const u=new URL("/private/",location.href);return [localStorage.getItem("secret"),document.cookie];',second),[None,'']);tool('session_close',session=second)
  nav();frame=tool('evaluate',session=sid,source='globalThis.activated=false;document.getElementById("go").onclick=()=>{activated=true};setTimeout(()=>{const u=new URL("/data",location.href);u.searchParams.set("x","1");fetch("/signal")},100)');old_ref=next(n['ref'] for n in frame['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');check('idle-pure-URL-work-signaled',signal.wait(2));tool('click',session=sid,ref=old_ref);check('pure-URL-data-keeps-unchanged-document-ref-valid',ev('activated'),'true')
  nav();check('URL-input-limit-is-atomic',data('const u=new URL("https://a.test/p");let e;try{u.pathname="x".repeat(65537)}catch(x){e=x.name}return [e,u.href];'),['QuotaExceededError','https://a.test/p']);check('URL-output-expansion-is-bounded',data('let e;try{new URL("https://a.test/"+"中".repeat(8000))}catch(x){e=x.name}return e;'),'QuotaExceededError')
  nav();ev('globalThis.kept=new URL("https://a.test/")')
  for _ in range(63):ev('for(let i=0;i<64;i++)new URL("https://a.test/")')
  ev('for(let i=0;i<63;i++)new URL("https://a.test/")');check('native-URL-object-credit-bound',data('let e;try{new URL("https://a.test/")}catch(x){e=x.name}return [e,kept.href];'),['QuotaExceededError','https://a.test/'])
  nav();check('new-document-renews-URL-credit',ev('new URL("https://a.test/").href'),'https://a.test/')
  nav()
  for _ in range(128):ev('for(let i=0;i<128;i++)URL.canParse("not absolute")')
  check('native-URL-operation-credit-bound',data('let e;try{URL.canParse("not absolute")}catch(x){e=x.name}return e;'),'QuotaExceededError');check('URL-quota-leaves-DOM-healthy',ev('document.getElementById("out").textContent'),'Ready')
  nav();ev('globalThis.outputURL=new URL("https://a.test/"+"x".repeat(30000));globalThis.outputQuota=null;globalThis.lastSearch="";globalThis.outputIndex=0')
  for _ in range(30):
   ev('if(outputQuota===null)for(let j=0;j<8;j++){try{outputURL.search="?n="+(outputIndex++);lastSearch=outputURL.search}catch(e){outputQuota=e.name;break}}')
   if ev('outputQuota')!='null':break
  check('URL-cumulative-output-quota-is-atomic',data('return [outputQuota,outputURL.search===lastSearch,outputIndex<240];'),['QuotaExceededError',True,True])
  nav();check('private-URL-native-global-is-absent',ev('typeof __rook_fetch'),'undefined');tool('session_close',session=sid)
 except BaseException as error:fatal=repr(error)
 finally:
  try:c.close();closed=dict(exit_code=c.proc.returncode,clean_exit=c.proc.returncode==0)
  except Exception as error:closed=dict(clean_exit=False,error=repr(error))
  for server in servers:server.shutdown();server.server_close()
  for t in threads:t.join(timeout=2)
 unchanged=inputs(binary)==before;report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual native URL data vs broker/document/session authority, forbidden/canonical HTTP targets, Fetch form body, idle unchanged refs, byte/object/operation quotas and recovery. Not hard native RSS/CPU or full URL/WebIDL/security audit.',**before,inputs_unchanged=unchanged,results=rows,http_requests=hits,forbidden_HTTP_requests=other_hits,cleanup=closed,fatal_error=fatal)
 output=R/args.output;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(report,indent=2)+'\n');print(dict(checks=len(rows),fatal_error=fatal,cleanup=closed));require(unchanged and fatal is None,'URL authority failure: '+str(fatal));require(closed['clean_exit'],'URL authority cleanup failed')
if __name__=='__main__':main()
