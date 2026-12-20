#!/usr/bin/env python3
"""Owned SVG CSS/geometry/hit outputs against fresh isolated Chrome contexts."""
import datetime,hashlib,json,sys
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();cases=json.loads((R/'benchmarks/vector-api.json').read_text());rows=[];client=McpClient([str(binary),'mcp']);chrome=ChromePipe();context=None;paths=[Path(__file__),R/'benchmarks/vector-api.json',R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session']
  for case in cases:
   tool('load',session=sid,html=case['html']);source='(()=>{'+case['source']+'})()';a=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+source+')')['page']['result']);tab,context=chrome.create(case['html']);b=chrome.evaluate(tab,source);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],correct=a==b==case['expected']);rows.append(row);print(json.dumps(row),flush=True);target=chrome.call('Target.getTargetInfo',session=tab)['targetInfo']['targetId'];chrome.call('Target.closeTarget',{'targetId':target});chrome.call('Target.disposeBrowserContext',{'browserContextId':context});context=None
  tool('session_close',session=sid)
 finally:
  client.close()
  try:
   if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
  finally:chrome.close()
 assert before==pins();(R/'reports/latest/vector-api-correctness.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned solid SVG CSS/presentation cascade, viewBox/child/instance geometry, actual fill/stroke/clip/paint-order/pointer hit outputs; fresh Chrome contexts/default1280x720. Not full SVG/DOM/CSSOM/geometry/platform or performance parity.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,chrome_stderr_tail=chrome.stderr_tail.decode(errors="replace"),results=rows),indent=2)+'\n');assert chrome.proc.returncode==0 and all(r['correct'] for r in rows);print(dict(cases=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
