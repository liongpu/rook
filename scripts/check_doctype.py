#!/usr/bin/env python3
"""Owned HTTP document-mode/DocumentType oracle and complete pinned tree data."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,threading,time
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
from check_html_tree import DUMP as TREE_DUMP
R=Path(__file__).resolve().parents[1]
SOURCE=R/'crates/rook-dom/data/html5-doctype01.dat'
DUMP=TREE_DUMP.replace('out.push(p+"<!DOCTYPE "+n.name+">")','out.push(p+"<!DOCTYPE "+n.name+((n.publicId||n.systemId)?\' "\'+n.publicId+\'" "\'+n.systemId+\'"\':\'\')+">")')
def cases(sources=SOURCE,corpus_path=R/'benchmarks/doctypes.json',both_scripting_modes=False):
 rows=[]
 if isinstance(sources,Path):sources=[sources]
 for source in sources:
  parts=source.read_bytes().decode('utf-8').split('#data\n');description=parts[0].split('#description\n',1)[1].rstrip('\n') if '#description\n' in parts[0] else None
  for i,part in enumerate(parts[1:]):
   html,rest=part.split('\n#errors\n',1);meta,expected=rest.split('#document\n',1);name='WPT-'+source.stem.removeprefix('html5-')+'-'+str(i+1);lines=meta.splitlines();modes=[False] if '#script-off' in lines else [True] if '#script-on' in lines or not both_scripting_modes else [True,False];context=None;expression=DUMP
   if '#document-fragment' in lines:
    context=lines[lines.index('#document-fragment')+1];uri,local=('http://www.w3.org/2000/svg',context[4:]) if context.startswith('svg ') else ('http://www.w3.org/1998/Math/MathML',context[5:]) if context.startswith('math ') else ('http://www.w3.org/1999/xhtml',context)
    setup='const holder=document.createElementNS('+json.dumps(uri)+','+json.dumps(local)+');holder.innerHTML='+json.dumps(html)+';const root=holder.content||holder;'
    expression=DUMP.replace('(()=>{const out=[];','(()=>{'+setup+'const out=[];').replace('for(const c of document.childNodes)','for(const c of root.childNodes)')
   tail=expected.split('\n\n#description\n',1);expected=tail[0];current_description=description;description=tail[1].rstrip('\n') if len(tail)>1 else None
   for enabled in modes:
    rows.append(dict(name=name+('-script-on' if enabled else '-script-off') if both_scripting_modes else name,source_case=name,upstream_description=current_description,html=html,http_html='<!doctype html>' if context else html,fragment_context=context,expression=expression,expected=expected.rstrip('\n'),upstream_parse_errors=meta,scripting_enabled=enabled,upstream=True))
 return rows+[dict(**r,upstream=False) for r in json.loads(corpus_path.read_text())]

def main():
 p=argparse.ArgumentParser();p.add_argument('binary',nargs='?',default='target/release/rook');p.add_argument('--output',default='reports/latest/doctype-correctness.json');p.add_argument('--record-only',action='store_true');p.add_argument('--manifest',default='build/doctype-tests.json');p.add_argument('--corpus',default='benchmarks/doctypes.json');a=p.parse_args();manifest=json.loads((R/a.manifest).read_text());sources=[R/f for f in manifest['files']];binary=Path(a.binary).resolve();corpus=cases(sources,R/a.corpus,manifest.get('both_scripting_modes',False));rows=[];hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   if not self.path.startswith('/case-'):self.send_error(404);return
   i=int(self.path.removeprefix('/case-'));body=corpus[i].get('http_html',corpus[i]['html']).encode();hits.append(i);self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8');self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe();context=None
 paths=[Path(__file__),*sources,R/'scripts/check_html_tree.py',R/a.manifest,R/a.corpus,R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sessions={True:tool('session_create')['session']}
  if any(not r.get('scripting_enabled',True) for r in corpus):
   try:sessions[False]=tool('session_create',scripting_enabled=False)['session']
   except Exception as e:sessions[False]=e
  for i,r in enumerate(corpus):
   enabled=r.get('scripting_enabled',True);sid=sessions[enabled];url=origin+'/case-'+str(i)
   try:
    if isinstance(sid,Exception):raise RuntimeError('Session configuration unsupported: '+str(sid))
    tool('navigate',session=sid,url=url);native=tool('evaluate',session=sid,source=r['expression'])['page']['result']
   except Exception as e:native={'exception':str(e)}
   cs,context=chrome.create('')
   chrome.call('Emulation.setScriptExecutionDisabled',dict(value=not enabled),cs)
   chrome.call('Page.navigate',dict(url=url),cs)
   for _ in range(100):
    if chrome.evaluate(cs,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
    time.sleep(.02)
   else:raise RuntimeError('Chrome DOCTYPE HTTP navigation timed out')
   try:reference=chrome.evaluate(cs,r['expression'])
   except Exception as e:reference={'exception':str(e)}
   policy=manifest.get('resource_policy_cases',{}).get(r['name']);native_standard=native==r['expected'];native_contract=native_standard if policy is None else isinstance(native,dict) and policy['expected_native_error'] in native.get('exception','');rows.append(dict(**r,native=native,chrome=reference,correct=native_contract and reference==r.get('expected_chrome',r['expected']),shared_expectation='expected_chrome' not in r and policy is None,native_standard_correct=native_standard,resource_policy=policy));print(r['name'],rows[-1]['correct'],flush=True);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
  for sid in sessions.values():
   if isinstance(sid,str):tool('session_close',session=sid)
 finally:
  client.close()
  if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
  chrome.close();server.shutdown();server.server_close();thread.join()
 if before!=pins():raise RuntimeError('DOCTYPE inputs changed')
 report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope=manifest['scope']+' Actual owned HTTP/Chrome documents and explicit expected outputs; no full HTML5/quirks layout/UTF16/PI-interface/performance/security claim.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,HTTP_document_captures=hits,upstream_cases=sum(r['upstream'] for r in corpus),upstream_source_cases=len({r['source_case'] for r in corpus if r['upstream']}),upstream_fragment_settings=sum(r['upstream'] and r['fragment_context'] is not None for r in corpus),owned_cases=sum(not r['upstream'] for r in corpus),shared_expectation_cases=sum(r['shared_expectation'] for r in rows),results=rows)
 out=Path(a.output);out.parent.mkdir(parents=True,exist_ok=True);out.write_text(json.dumps(report,indent=2)+'\n');print('passed',sum(r['correct'] for r in rows),'of',len(rows))
 if chrome.proc.returncode!=0:raise RuntimeError('Chrome did not exit normally')
 if not a.record_only and not all(r['correct'] for r in rows):raise RuntimeError('DOCTYPE contract failure')
if __name__=='__main__':main()
