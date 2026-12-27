#!/usr/bin/env python3
"""Real native pixels against same-font Chrome. Flat RGB and declared image/glyph tolerances."""
import base64,datetime,functools,hashlib,json,sys,threading
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
from png_capture import capture_png,decode_png
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'target/release/rook').resolve();cases=json.loads((ROOT/'benchmarks/raster.json').read_text());font_manifest=json.loads((ROOT/'build/fonts.json').read_text());fonts={Path(f['path']).name:ROOT/f['path'] for f in font_manifest['files'] if f['path'].endswith('.ttf')};hits=[];rows=[]
    paths=[Path(__file__),ROOT/'scripts/png_capture.py',ROOT/'scripts/chrome_pipe.py',ROOT/'scripts/mcp_client.py',ROOT/'benchmarks/raster.json',ROOT/'build/fonts.json',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework'),*fonts.values(),*sorted((ROOT/'benchmarks/fixtures/images').iterdir())];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*a):pass
        def do_GET(self):
            name=self.path.removeprefix('/')
            if name not in fonts:return super().do_GET()
            data=fonts[name].read_bytes();hits.append(dict(name=name,sha256=hashlib.sha256(data).hexdigest()));self.send_response(200);self.send_header('Access-Control-Allow-Origin','*');self.send_header('Content-Type','font/ttf');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe();context=None
    def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
    try:
        client.initialize();sid=tool('session_create')['session']
        tool('load',session=sid,html='<p>Owned</p>',url=origin+'/');tool('set_viewport',session=sid,width=320,height=240)
        session,context=chrome.create('<p>Owned</p>');chrome.call('Emulation.setDeviceMetricsOverride',{'width':320,'height':240,'deviceScaleFactor':1,'mobile':False},session);chrome.call('Emulation.setScrollbarsHidden',{'hidden':True},session)
        specs=[dict(family='Noto Sans Arabic' if 'Arabic' in name else 'Noto Sans',url=origin+'/'+name,weight='700' if 'Bold' in name else '400',style='italic' if 'Italic' in name else 'normal') for name in fonts]
        loaded=chrome.evaluate(session,'(async()=>{for(const s of '+json.dumps(specs)+'){const f=new FontFace(s.family,`url(${s.url})`,{weight:s.weight,style:s.style});await f.load();document.fonts.add(f)}await document.fonts.ready;return [...document.fonts].map(f=>[f.family,f.weight,f.style,f.status])})()');assert len(loaded)==5 and all(f[-1]=='loaded' for f in loaded)
        base='<base href="'+origin+'/"><style>*{scrollbar-width:none}html{font:16px/20px "Noto Sans","Noto Sans Arabic"}body{margin:0}</style>'
        for case in cases:
            html=base+case['html'];tool('load',session=sid,url=origin+'/',html=html);
            if case.get('source'):tool('evaluate',session=sid,source=case['source'])
            meta,native=capture_png(tool,sid)
            chrome.evaluate(session,'(async()=>{document.body.innerHTML='+json.dumps(html)+';window.scrollTo(0,0);await document.fonts.ready;await Promise.all([...document.querySelectorAll("img")].map(i=>i.decode().catch(()=>{})));'+case.get('source','')+';await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));return true})()')
            reference=base64.b64decode(chrome.call('Page.captureScreenshot',{'format':'png','fromSurface':True,'captureBeyondViewport':False},session)['data']);a=decode_png(native,meta,reconstruct=True);b=decode_png(reference,allow_rgb=True,reconstruct=True);assert (a['width'],a['height'])==(b['width'],b['height'])==(320,240)
            x,y=a['rgba'],b['rgba'];max_delta=0;total=0;different=0;intersection=union=mass_a=mass_b=0.;bounds_a=[];bounds_b=[]
            for i in range(0,len(x),4):
                ds=[abs(x[i+j]-y[i+j]) for j in range(4)];m=max(ds);max_delta=max(max_delta,m);total+=sum(ds[:3]);different+=m>1
                ia=1-min(x[i:i+3])/255.;ib=1-min(y[i:i+3])/255.;mass_a+=ia;mass_b+=ib;intersection+=min(ia,ib);union+=max(ia,ib)
                if ia>.06:bounds_a.append((i//4%320,i//4//320))
                if ib>.06:bounds_b.append((i//4%320,i//4//320))
            def bounds(points):return [min(p[0] for p in points),min(p[1] for p in points),max(p[0] for p in points),max(p[1] for p in points)] if points else None
            ba,bb=bounds(bounds_a),bounds(bounds_b);mean=total/(320*240*3);iou=intersection/union if union else 1.;mass_delta=abs(mass_a-mass_b)/mass_b if mass_b else 0. if not mass_a else 1.;kind=case['comparison']
            if kind=='flat':ok=max_delta<=1
            elif kind=='jpeg':ok=mean<=2 and max_delta<=8 and iou>=.9 and mass_delta<=.05
            elif kind=='image':ok=mean<=2 and different/(320*240)<=.1 and iou>=.85 and mass_delta<=.12
            elif kind=='glyph':ok=ba is not None and bb is not None and max(abs(v-w) for v,w in zip(ba,bb))<=2 and mass_delta<=.15 and iou>=.65
            else:ok=mean<=.6 and different/(320*240)<=.04 and iou>=.85 and mass_delta<=.08
            if case.get('expected_by_engine'):
                def golden(spec):
                    out=bytearray([255,255,255,255])*(320*240)
                    for yy in range(spec['height']):
                        for xx in range(spec['red_until_x']):
                            at=(yy*320+xx)*4;out[at:at+4]=bytes([0,0,255,255] if xx<spec['blue_until_x'] else [255,0,0,255])
                    return out
                ok=x==golden(case['expected_by_engine']['rook']) and y==golden(case['expected_by_engine']['chrome'])
                (ROOT/'reports/latest/raster-reverse-rook.png').write_bytes(native);(ROOT/'reports/latest/raster-reverse-chrome.png').write_bytes(reference)
            row=dict(name=case['name'],comparison=kind,correct=ok,shared_expectation=not bool(case.get('expected_by_engine')),reference_note=case.get('reference_note'),native_png_sha256=hashlib.sha256(native).hexdigest(),chrome_png_sha256=hashlib.sha256(reference).hexdigest(),native_png_bytes=len(native),chrome_png_bytes=len(reference),max_channel_delta=max_delta,mean_RGB_absolute_delta=mean,pixels_delta_gt1=different,weighted_ink_IoU=iou,ink_mass_relative_delta=mass_delta,native_ink_bounds=ba,chrome_ink_bounds=bb);rows.append(row);print(json.dumps(row),flush=True)
            if not ok:
                folder=ROOT/'target/raster-diffs';folder.mkdir(exist_ok=True);(folder/(case['name']+'-native.png')).write_bytes(native);(folder/(case['name']+'-chrome.png')).write_bytes(reference)
        tool('session_close',session=sid)
    finally:
        client.close()
        try:
            if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
        finally:chrome.close();server.shutdown();server.server_close();thread.join()
    assert pins()==before
    artifacts={str(p.relative_to(ROOT)):dict(bytes=p.stat().st_size,sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for p in [ROOT/'reports/latest/raster-reverse-rook.png',ROOT/'reports/latest/raster-reverse-chrome.png']}
    report=dict(artifacts=artifacts,generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual CPU PNG vs isolated Chrome, same five pinned fonts/viewport. Flat RGB tolerance1; image interpolation/global error and glyph coverage/bounds tolerances explicit, not full pixel/WPT/security/performance parity',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,chrome_stderr_tail=chrome.stderr_tail[-4000:].decode(errors="replace"),chrome_loaded_fonts=loaded,actual_font_http_responses=hits,viewport={'width':320,'height':240},chrome_scrollbars_hidden=True,tolerances={'flat_max_channel_delta':1,'image_mean_RGB_delta':2,'jpeg_mean_RGB_delta':2,'jpeg_max_channel_delta':8,'jpeg_weighted_ink_IoU_min':.9,'jpeg_mass_relative_delta':.05,'image_changed_pixel_fraction':.1,'image_weighted_ink_IoU_min':.85,'image_mass_relative_delta':.12,'glyph_bounds_delta':2,'glyph_mass_relative_delta':.15,'glyph_weighted_ink_IoU_min':.65,'mixed_mean_RGB_delta':.6,'mixed_changed_pixel_fraction':.04,'mixed_weighted_ink_IoU_min':.85,'mixed_mass_relative_delta':.08},results=rows)
    (ROOT/'reports/latest/raster-correctness.json').write_text(json.dumps(report,indent=2)+'\n');print(dict(cases=len(rows),correct=sum(r['correct'] for r in rows)));assert chrome.proc.returncode==0 and len(hits)==5 and all(r['correct'] for r in rows)
if __name__=='__main__':main()
