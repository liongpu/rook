#!/usr/bin/env python3
"""Public GET-only HTTPS -> native short viewport -> scroll -> actual PNG smoke."""
import argparse,datetime,hashlib,json,sys
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
from png_capture import capture_png,decode_png
R=Path(__file__).resolve().parents[1]
def main():
 parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default=str(R/'target/release/rook'));parser.add_argument('--record-capability',action='store_true');args=parser.parse_args();binary=Path(args.binary).resolve();paths=[Path(__file__),R/'scripts/mcp_client.py',R/'scripts/png_capture.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();client=McpClient([str(binary),'mcp']);report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual public HTTPS Example Domain GET,320x240 native viewport/scroll/PNG smoke. Default requires actual pixels and scrolling; optional record-capability mode explicitly records unsupported paint as a diagnostic only. No site modification, whole-page pixel reference, broad compatibility/performance or production-security claim.',input_sha256=before,ok=False)
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session'];page=tool('navigate',session=sid,url='https://example.com/');assert page['page']['http_status']==200 and page['page']['snapshot']['title']=='Example Domain';report['page_dom_sha256']=hashlib.sha256(tool('evaluate',session=sid,source='document.documentElement.outerHTML')['page']['result'].encode()).hexdigest();report['observed_features']=json.loads(tool('evaluate',session=sid,source='JSON.stringify({SVG:document.querySelectorAll("svg").length,paragraphs:document.querySelectorAll("p").length})')['page']['result']);tool('set_viewport',session=sid,width=320,height=240);_,first=capture_png(tool,sid);page=tool('scroll',session=sid,x=0,y=100000);metrics=json.loads(page['page']['result']);assert metrics['top']>0;meta,data=capture_png(tool,sid);image=decode_png(data,meta,reconstruct=True);assert (image['width'],image['height'])==(320,240) and data!=first;assert sum(min(image['rgba'][i:i+3])<180 for i in range(0,len(image['rgba']),4))>100;out=R/'reports/latest/live-scroll.png';out.write_bytes(data);report.update(ok=True,classification='rendered',native_scroll=metrics,first_PNG_sha256=hashlib.sha256(first).hexdigest(),artifacts={str(out.relative_to(R)):dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())});tool('session_close',session=sid)
 except Exception as e:
  report['error']=str(e);report['classification']='unsupported' if any(s in str(e) for s in ['layout foreign elements','native paint group opacity']) else 'failed'
  if report['classification']=='unsupported':report['healthy_after_render_rejection']=tool('evaluate',session=sid,source='document.title')['page']['result']=='Example Domain'

 finally:client.close()
 assert pins()==before;report['inputs_unchanged']=True;(R/'reports/latest/live-scroll.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2));assert report['ok'] or (args.record_capability and report.get('classification')=='unsupported' and report.get('healthy_after_render_rejection') is True)
if __name__=='__main__':main()
