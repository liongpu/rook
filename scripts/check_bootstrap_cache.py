#!/usr/bin/env python3
"""Verify embedded trusted cache bytes and actual fresh-world browser behavior."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,re
from pathlib import Path
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def main():
 parser=argparse.ArgumentParser(description=__doc__)
 parser.add_argument('rook',nargs='?',type=Path,default=R/'target/release/rook')
 parser.add_argument('--output',type=Path,default=R/'reports/latest/bootstrap-cache.json')
 args=parser.parse_args()
 binary=args.rook.resolve()
 build_dir=binary.parent/'build'
 if not build_dir.is_dir():
  build_dir=R/'target/release/build'
 rows=[];caches={};worker=(binary.parent/'rook-worker').read_bytes()
 paths=[Path(__file__),R/'scripts/mcp_client.py',R/'Cargo.toml',R/'Cargo.lock',R/'crates/rook-runtime/build.rs',R/'crates/rook-runtime/Cargo.toml',R/'crates/rook-runtime/src/bootstrap.rs',*[R/'crates/rook-runtime/src'/f'{n}.js' for n in ['dom','navigator','fetch']],binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def check(name,actual,expected=True):
  row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);assert row['correct'],row
 for name in ['dom','navigator','fetch']:
  matches={}
  for p in build_dir.glob(f'rook-runtime-*/out/{name}.cache.bin'):
   data=p.read_bytes()
   if data and worker.count(data)==1:
    tag=p.with_name('bootstrap_tag.rs').read_text();assert re.fullmatch(r'const BUILD_TAG: u32 = [0-9]+;\nconst BUILD_V8_VERSION: &str = "[^"\r\n]+";\n',tag);matches[hashlib.sha256(data).hexdigest()]=dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest(),build_tag=int(re.search('[0-9]+',tag.split('=')[1]).group()))
  check('one-embedded-'+name+'-cache',len(matches),1);caches[name]=next(iter(matches.values()));check(name+'-size-bound',caches[name]['bytes']<=1024*1024)
 check('one-version-flags-tag',len({x['build_tag'] for x in caches.values()}),1)
 client=McpClient([str(binary),'mcp'])
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 def evaluate(s,source):return tool('evaluate',session=s,source=source)['page']['result']
 try:
  client.initialize();a=tool('session_create')['session'];b=tool('session_create')['session'];html='<input id=x value=initial>'
  tool('load',session=a,html=html,url='https://one.example/');tool('load',session=b,html=html,url='https://two.example/')
  evaluate(a,'globalThis.privateCacheMarker="private";Object.prototype.privateCacheMarker=42;document.getElementById("x").value="private";Request.prototype.privateCacheMarker=42;HTMLInputElement.prototype.privateCacheMarker=42;')
  view='JSON.stringify([typeof privateCacheMarker,Object.hasOwn(Object.prototype,"privateCacheMarker"),Object.hasOwn(Request.prototype,"privateCacheMarker"),Object.hasOwn(HTMLInputElement.prototype,"privateCacheMarker"),document.getElementById("x").value,typeof __rook_dom,typeof __rook_fetch])'
  check('separate-session-fresh-native-world',json.loads(evaluate(b,view)),['undefined',False,False,False,'initial','undefined','undefined'])
  tool('load',session=a,html=html,url='https://three.example/')
  check('reload-fresh-native-world',json.loads(evaluate(a,view)),['undefined',False,False,False,'initial','undefined','undefined'])
  check('URL-callback-belongs-to-fresh-host',evaluate(a,'new Request("/own").url'),'https://three.example/own')
  check('other-URL-callback-remains-separate',evaluate(b,'new Request("/own").url'),'https://two.example/own')
  # User page code is compiled normally and can mutate its own current world.
  check('page-source-is-still-executed',evaluate(a,'globalThis.pageCounter=(globalThis.pageCounter||0)+1;String(pageCounter)'),'1')
  tool('session_close',session=a);tool('session_close',session=b)
 finally:client.close()
 assert pins()==before
 report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='exact original generated code-cache blobs present once in actual worker, bounded size/one build compatibility tag and actual MCP fresh-session/reload/prototype/DOM/Fetch callback state. Unit gates separately require actual V8 cache acceptance and incompatible-tag source fallback. These three artifacts are compile-only caches, distinct from the build-only JS image checked by check_bootstrap_snapshot.py. No arbitrary page cache, hard resource isolation, sustained fuzz or security audit claim.',input_sha256=before,inputs_unchanged=True,caches=caches,total_cache_bytes=sum(x['bytes'] for x in caches.values()),results=rows)
 args.output.parent.mkdir(parents=True,exist_ok=True)
 args.output.write_text(json.dumps(report,indent=2)+'\n');print({'checks':len(rows),'cache_bytes':report['total_cache_bytes']})
if __name__=='__main__':main()
