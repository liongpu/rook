#!/usr/bin/env python3
"""Actual native scroll geometry and pixels against isolated Chrome, no scrollbar gutters."""
import base64,datetime,hashlib,json,sys
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
from png_capture import capture_png,decode_png
R=Path(__file__).resolve().parents[1]
def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();cases=json.loads((R/'benchmarks/scroll.json').read_text());rows=[];client=McpClient([str(binary),'mcp']);chrome=ChromePipe();context=None
 paths=[Path(__file__),R/'benchmarks/scroll.json',R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',R/'scripts/png_capture.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 assert all('scrollbar-width:none' in c['html'] for c in cases),'Scroll reference profile requires explicit no-gutter CSS in every case'
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session'];tool('load',session=sid,html='<p>Owned</p>');tool('set_viewport',session=sid,width=320,height=240);tab,context=chrome.create('<p>Owned</p>');chrome.call('Emulation.setDeviceMetricsOverride',{'width':320,'height':240,'deviceScaleFactor':1,'mobile':False},tab)
  for case in cases:
   html=case['html'];tool('load',session=sid,html=html);chrome.evaluate(tab,'document.body.innerHTML='+json.dumps(html)+';window.scrollTo(0,0);true');source=('(async()=>{' if case.get('async') else '(()=>{')+case['source']+'})()'
   if case.get('async'):
    tool('evaluate',session=sid,source='globalThis.__scrollOwnedResult=null;'+source+'.then(v=>globalThis.__scrollOwnedResult=JSON.stringify(v),e=>globalThis.__scrollOwnedResult=JSON.stringify({exception:String(e)}));undefined')
    native=json.loads(tool('evaluate',session=sid,source='__scrollOwnedResult')['page']['result'])
   else:native=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+source+')')['page']['result'])
   reference=chrome.evaluate(tab,source);ok=native==reference==case['expected']
   meta,data=capture_png(tool,sid);chrome.evaluate(tab,'new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');ref=base64.b64decode(chrome.call('Page.captureScreenshot',{'format':'png','captureBeyondViewport':False},tab)['data']);a=decode_png(data,meta,reconstruct=True);b=decode_png(ref,allow_rgb=True,reconstruct=True);delta=max(abs(x-y) for x,y in zip(a['rgba'],b['rgba']));pixels=delta<=1;row=dict(name=case['name'],native=native,chrome=reference,expected=case['expected'],same_output=ok,pixels_correct=pixels,max_channel_delta=delta,PNG_sha256={'rook':hashlib.sha256(data).hexdigest(),'chrome':hashlib.sha256(ref).hexdigest()},correct=ok and pixels);rows.append(row);print(json.dumps(row),flush=True)
  tool('session_close',session=sid)
 finally:
  client.close()
  try:
   if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
  finally:chrome.close()
 assert before==pins();report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned native root/nested scroll geometry/hit and actual PNG vs isolated Chrome;320x240/dpr1 and authored scrollbar-width:none removes Chrome classic gutters, native has no scrollbar UI. Flat empty-box cases, RGB tolerance1. No smooth/RTL-reverse origins/full clipping/platform/WPT/performance parity claim.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,results=rows);(R/'reports/latest/scroll-correctness.json').write_text(json.dumps(report,indent=2)+'\n');assert chrome.proc.returncode==0 and all(r['correct'] for r in rows);print(dict(cases=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
