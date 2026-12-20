#!/usr/bin/env python3
"""Actual widget geometry under explicitly matched authored CSS vs Chrome."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json
from pathlib import Path
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();c=ChromePipe();client=McpClient([str(binary),'mcp']);ctx=None;rows=[];paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker',CHROME];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 style='<style>body{margin:0}input,textarea,select{display:block;box-sizing:content-box;width:100px;height:30px;padding:4px;margin:2px;border:0;appearance:none;font:16px/20px sans-serif}</style>'
 cases=[('text','<input id=x value=Hello>'),('password','<input id=x type=password value=Secret>'),('area','<textarea id=x>Text</textarea>'),('select','<select id=x><option>One</option></select>'),('checkbox','<input id=x type=checkbox>'),('radio','<input id=x type=radio>')]
 source='(()=>{const r=document.getElementById("x").getBoundingClientRect();return [r.x,r.y,r.width,r.height,getComputedStyle(document.getElementById("x")).appearance]})()'
 try:
  client.initialize();sid=tool('session_create')['session']
  for name,html in cases:
   tool('load',session=sid,html=style+html);s,ctx=c.create(style+html);a=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+source+')')['page']['result']);b=c.evaluate(s,source);row=dict(name=name,native=a,chrome=b,expected=[2,2,108,38,'none'],correct=a==b==[2,2,108,38,'none']);rows.append(row);print(row,flush=True);target=c.call('Target.getTargetInfo',session=s)['targetInfo']['targetId'];c.call('Target.closeTarget',dict(targetId=target));c.call('Target.disposeBrowserContext',dict(browserContextId=ctx));ctx=None
  tool('session_close',session=sid)
 finally:
  client.close()
  if ctx:c.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  c.close()
 assert pins()==before;(R/'reports/latest/widgets-correctness.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned CSS fixed content dimensions/padding/margin/appearance-none boxes against Chrome. Rook default widget theme/font/intrinsic sizing/selection/caret/popups/platform and full form semantics remain separate; no performance or pixel parity claim.',input_sha256=before,inputs_unchanged=True,chrome=c.version,chrome_returncode=c.proc.returncode,results=rows),indent=2)+'\n');assert all(r['correct'] for r in rows) and c.proc.returncode==0
if __name__=='__main__':main()
