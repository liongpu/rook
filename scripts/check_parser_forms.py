#!/usr/bin/env python3
"""Complete pinned form-owner sources through owned HTTP and a synchronous shim."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,re,threading,time
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
SHIM=r'''(()=>{const r=globalThis.__rookWPT={results:[],assertions:0};function val(x){try{return typeof x+":"+String(x)}catch{return "unprintable"}}function fail(m){throw Error(m||"assertion failed")}globalThis.assert_equals=(a,b,m)=>{r.assertions++;if(!Object.is(a,b))fail((m||"")+" expected "+val(b)+" got "+val(a))};globalThis.assert_false=(a,m)=>{r.assertions++;if(a!==false)fail(m)};globalThis.assert_true=(a,m)=>{r.assertions++;if(a!==true)fail(m)};globalThis.assert_array_equals=(a,b,m)=>{r.assertions++;a=Array.from(a);b=Array.from(b);if(a.length!==b.length||a.some((x,i)=>!Object.is(x,b[i])))fail(m)};globalThis.assert_throws_js=(ctor,f,m)=>{r.assertions++;let caught;try{f()}catch(e){caught=e}if(!(caught instanceof ctor))fail((m||"")+" expected "+ctor.name+" got "+(caught?val(caught):"no exception"))};globalThis.test=(f,name="unnamed")=>{const cleanup=[],t={add_cleanup(fn){cleanup.push(fn)}};let error;try{f.call(t)}catch(e){error=String(e)}finally{for(let i=cleanup.length-1;i>=0;i--)try{cleanup[i]()}catch(e){error=error||String(e)}}r.results.push(error?{name,correct:false,error}:{name,correct:true})}})()'''
def main():
 p=argparse.ArgumentParser();p.add_argument('binary',nargs='?',default='target/release/rook');p.add_argument('--output',default='reports/latest/parser-form-correctness.json');p.add_argument('--manifest',default='build/form-owner-tests.json');p.add_argument('--corpus',default='benchmarks/parser-forms.json');p.add_argument('--record-only',action='store_true');a=p.parse_args();binary=Path(a.binary).resolve();manifest=json.loads((R/a.manifest).read_text());files=list(manifest['files']);owned=json.loads((R/a.corpus).read_text());rows=[];hits=[];bodies={('/upstream-'+str(i)): (R/f).read_bytes() for i,f in enumerate(files)};bodies.update({('/owned-'+str(i)):r['html'].encode() for i,r in enumerate(owned)})
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   hits.append(self.path)
   if self.path=='/resources/testharness.js':body=SHIM.encode();mime='text/javascript'
   elif self.path=='/resources/testharnessreport.js':body=b'/* original reduced synchronous runner; no upstream report harness */';mime='text/javascript'
   elif self.path in bodies:body=bodies[self.path];mime='text/html;charset=utf-8'
   else:self.send_error(404);return
   self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe();context=None
 paths=[Path(__file__),R/a.corpus,R/a.manifest,*[R/f for f in files],R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session']
  corpus=[]
  for i,f in enumerate(files):corpus.append(dict(name=f,path='/upstream-'+str(i),expression='JSON.stringify(globalThis.__rookWPT)',expected_tests=len(re.findall(r'\btest\(', (R/f).read_text()))))
  corpus += [dict(**r,path='/owned-'+str(i)) for i,r in enumerate(owned)]
  for r in corpus:
   url=origin+r['path'];expression=r['expression']
   try:tool('navigate',session=sid,url=url);native=tool('evaluate',session=sid,source=expression)['page']['result']
   except Exception as e:native={'exception':str(e)}
   cs,context=chrome.create('');chrome.call('Page.navigate',dict(url=url),cs)
   for _ in range(100):
    if chrome.evaluate(cs,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
    time.sleep(.02)
   else:raise RuntimeError('Chrome form-owner HTTP navigation timed out')
   try:reference=chrome.evaluate(cs,expression)
   except Exception as e:reference={'exception':str(e)}
   reference_note=manifest.get('reference_differences',{}).get(Path(r['name']).name)
   native_standard_correct=None;chrome_standard_correct=None
   if 'expected_tests' in r:
    def parsed(v):
     if not isinstance(v,str):return None
     x=json.loads(v);return x if len(x['results'])==r['expected_tests'] else None
    nr=parsed(native);cr=parsed(reference);native_standard_correct=nr is not None and all(t['correct'] for t in nr['results']);chrome_standard_correct=cr is not None and all(t['correct'] for t in cr['results'])
    if reference_note:
     ok=native_standard_correct and cr is not None and [t['name'] for t in cr['results'] if not t['correct']]==reference_note['chrome_failed_tests'] and [t['name'] for t in nr['results']]==[t['name'] for t in cr['results']]
    else:ok=native_standard_correct and chrome_standard_correct and native==reference
   else:ok=native==r['expected'] and reference==r.get('expected_chrome',r['expected'])
   rows.append(dict(**r,native=native,chrome=reference,correct=ok,shared_expectation='expected_chrome' not in r and reference_note is None,native_standard_correct=native_standard_correct,chrome_standard_correct=chrome_standard_correct,upstream_reference_note=reference_note));print(r['name'],ok,flush=True);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
  tool('session_close',session=sid)
 finally:
  client.close()
  if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
  chrome.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();out=Path(a.output);out.parent.mkdir(parents=True,exist_ok=True);out.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope=manifest['scope']+' Native DOM/collection/legacy form contracts plus owned document/fragment/mutation cases. No full legacy form named/past-name WebIDL or full HTML5/performance/security claim.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,HTTP_requests=hits,shared_expectation_cases=sum(r['shared_expectation'] for r in rows),upstream_native_standard_passed=sum(sum(t['correct'] for t in json.loads(r['native'])['results']) for r in rows if 'expected_tests' in r and isinstance(r['native'],str)),upstream_chrome_standard_passed=sum(sum(t['correct'] for t in json.loads(r['chrome'])['results']) for r in rows if 'expected_tests' in r and isinstance(r['chrome'],str)),upstream_files=len(files),upstream_tests=sum(r['expected_tests'] for r in rows if 'expected_tests' in r),owned_cases=len(owned),results=rows),indent=2)+'\n');print('passed',sum(r['correct'] for r in rows),'of',len(rows));assert chrome.proc.returncode==0
 if not a.record_only:assert all(r['correct'] for r in rows)
if __name__=='__main__':main()
