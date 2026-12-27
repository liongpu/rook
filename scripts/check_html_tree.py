#!/usr/bin/env python3
"""Unmodified pinned WPT table/formatting tree corpora through actual HTTP and disposable Chrome."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,threading,time
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
SOURCES=[R/'crates/rook-dom/data'/('html5-'+name) for name in ['tables01.dat','adoption01.dat','adoption02.dat','scripted_adoption01.dat']]
SOURCE=SOURCES[0]
DUMP=r'''(()=>{const out=[];function visit(n,d){const p="| "+"  ".repeat(d);if(n.nodeType===1){const ns=n.namespaceURI==="http://www.w3.org/2000/svg"?"svg ":n.namespaceURI==="http://www.w3.org/1998/Math/MathML"?"math ":"";out.push(p+"<"+ns+n.localName+">");const attrs=n.getAttributeNames().map(k=>{for(const [prefix,uri] of [["xml","http://www.w3.org/XML/1998/namespace"],["xlink","http://www.w3.org/1999/xlink"],["xmlns","http://www.w3.org/2000/xmlns/"]]){const local=k===prefix&&prefix==="xmlns"?k:k.startsWith(prefix+":")?k.slice(prefix.length+1):null;if(local!==null&&n.hasAttributeNS(uri,local))return [prefix+" "+local,n.getAttributeNS(uri,local)]}return [k,n.getAttribute(k)]}).sort((a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0);for(const [k,v] of attrs)out.push(p+"  "+k+'="'+v+'"');for(const c of n.childNodes)visit(c,d+1);if(n.localName==="template"&&n.content){out.push(p+"  content");for(const c of n.content.childNodes)visit(c,d+2)}}else if(n.nodeType===3)out.push(p+'"'+n.data+'"');else if(n.nodeType===8)out.push(p+"<!-- "+n.data+" -->");else if(n.nodeType===7)out.push(p+"<?"+n.target+" "+n.data+"?>");else if(n.nodeType===10)out.push(p+"<!DOCTYPE "+n.name+">")}for(const c of document.childNodes)visit(c,0);return out.join("\n")})()'''
def cases():
 rows=[]
 for path in SOURCES:
  for i,part in enumerate(path.read_text().split('#data\n')[1:]):
   source,other=part.split('\n#errors\n',1);meta,expected=other.split('\n#document\n',1);fragment=meta.split('#document-fragment\n',1)[1].splitlines()[0] if '#document-fragment\n' in meta else None
   rows.append(dict(name='WPT-'+path.name.removeprefix('html5-')+'-'+str(i+1),html=source,expected=expected.rstrip('\n'),upstream_parse_errors=meta,contract='WPT-tree-dump',fragment_context=fragment,upstream_file=str(path.relative_to(R))))
 for case in json.loads((R/'benchmarks/dom-tree.json').read_text()):rows.append(dict(**case,upstream_parse_errors=None,contract=case.get('contract','owned-body-HTML')))
 return rows

def main():
 parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');parser.add_argument('--output',default='reports/latest/html-tree-correctness.json');parser.add_argument('--record-only',action='store_true');args=parser.parse_args();binary=Path(args.binary).resolve();rows=[];corpus=cases();hits=[]
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   if not self.path.startswith('/case-'):self.send_error(404);return
   index=int(self.path.removeprefix('/case-'));body=(b'<!doctype html><p>Owned fragment fixture</p>' if corpus[index].get('fragment_context') else corpus[index]['html'].encode());hits.append(index);self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8');self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe();context=None
 paths=[Path(__file__),*SOURCES,R/'benchmarks/dom-tree.json',R/'build/html-tree-tests.json',R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();session=tool('session_create')['session']
  for i,case in enumerate(corpus):
   url=origin+'/case-'+str(i)
   try:
    tool('navigate',session=session,url=url);expression=case.get('expression',DUMP if case['contract']=='WPT-tree-dump' else 'document.body.innerHTML')
    if case.get('fragment_context'):
     extraction=case.get('expression',DUMP.replace('document.childNodes','root.childNodes') if case['contract']=='WPT-tree-dump' else 'root.innerHTML')
     expression='(()=>{const host=document.createElement('+json.dumps(case['fragment_context'])+');document.body.append(host);host.innerHTML='+json.dumps(case['html'])+';const root=host.content||host;return '+extraction+'})()'
    actual=tool('evaluate',session=session,source=expression)['page']['result']
   except Exception as error:actual={'exception':str(error)}
   cs,context=chrome.create('');chrome.call('Page.navigate',dict(url=url),cs)
   for _ in range(100):
    if chrome.evaluate(cs,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
    time.sleep(.02)
   else:raise RuntimeError('Chrome owned WPT document navigation timeout')
   reference=chrome.evaluate(cs,expression);row=dict(**case,native=actual,chrome=reference,correct=actual==case['expected'] and reference==case['expected']);rows.append(row);print(case['name'],row['correct'],flush=True);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
  tool('session_close',session=session)
 finally:
  client.close()
  if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
  chrome.close();server.shutdown();server.server_close();thread.join()
 assert before==pins();output=Path(args.output);output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='entire unmodified pinned WPT tables01/adoption01/adoption02/scripted_adoption01 corpora, document and fragment trees through actual owned HTTP native parser and disposable Chrome contexts. Exact namespace/attribute/text tree dump; upstream parse errors retained but error-location/API conformance not evaluated. No complete WPT/HTML5, table layout, performance or security audit claim.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,HTTP_document_captures=hits,corpus_cases=len(corpus),WPT_cases=42,WPT_table_cases=19,WPT_adoption_cases=22,WPT_scripted_adoption_cases=1,owned_cases=len(corpus)-42,results=rows),indent=2)+'\n');print('passed',sum(r['correct'] for r in rows),'of',len(rows));assert chrome.proc.returncode==0
 if not args.record_only:assert all(r['correct'] for r in rows)
if __name__=='__main__':main()
