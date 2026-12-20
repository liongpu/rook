#!/usr/bin/env python3
"""Rook-only full native PNG capture/read/validation costs. No absent renderer comparison."""
import argparse,datetime,functools,hashlib,json,platform,statistics,sys,threading,time
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
sys.dont_write_bytecode=True
import psutil
from benchmark_warm_browsers import Memory,cpu_tree
from benchmark_browsers import percentile
from mcp_client import McpClient
from png_capture import capture_png,decode_png
ROOT=Path(__file__).resolve().parents[1]
def main():
    p=argparse.ArgumentParser();p.add_argument('--rook',default='target/release/rook');p.add_argument('--output',default='reports/latest/raster-benchmark.json');args=p.parse_args();binary=Path(args.rook).resolve();rows=[];batches=[];cleanup=[];warmups=[];summary=[]
    paths=[Path(__file__),ROOT/'scripts/png_capture.py',ROOT/'scripts/mcp_client.py',ROOT/'scripts/benchmark_warm_browsers.py',ROOT/'scripts/benchmark_browsers.py',ROOT/'benchmarks/fixtures/layout-preview.html',ROOT/'benchmarks/fixtures/raster-photo.html',ROOT/'benchmarks/fixtures/scroll-preview.html',ROOT/'reports/latest/scroll-preview.json',ROOT/'benchmarks/fixtures/vector-preview.html',ROOT/'reports/latest/vector-preview.json',ROOT/'benchmarks/fixtures/images/checker.png',ROOT/'benchmarks/fixtures/images/noise.jpg',ROOT/'reports/latest/native-preview.json',ROOT/'reports/latest/raster-correctness.json',binary,binary.parent/'rook-worker']+sorted(p for p in (ROOT/'vendor').rglob('*') if p.is_file())+[ROOT/'build/reqwest-source.json',ROOT/'build/tls-fixtures.json',ROOT/'scripts/verify_reqwest.py'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*a):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')));thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    try:
        for profile,fixture,width,height in [('native-glyphs-RGBA-flex','layout-preview.html',1280,720),('native-photo-large-PNG','raster-photo.html',512,512),('native-scroll-clip-point','scroll-preview.html',640,360),('native-SVG-paths-use-group','vector-preview.html',480,320)]:
            client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);sid=None
            def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
            try:
                client.initialize();sid=tool('session_create')['session'];tool('load',session=sid,html='<p>Owned</p>');tool('set_viewport',session=sid,width=width,height=height);tool('navigate',session=sid,url=origin+'/'+fixture)
                if profile=='native-glyphs-RGBA-flex':
                    meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=340,y=470)
                if profile=='native-SVG-paths-use-group':
                    meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=410,y=200);assert tool('evaluate',session=sid,source='document.getElementById("status").textContent')['page']['result']=='Hello Rook'
                if profile=='native-scroll-clip-point':
                    page=tool('scroll',session=sid,x=0,y=280);ref=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='port');tool('scroll',session=sid,ref=ref,x=0,y=100);meta,_=capture_png(tool,sid);tool('click_at',session=sid,frame=meta['frame'],x=400,y=100)
                meta,png=capture_png(tool,sid);golden=hashlib.sha256(png).hexdigest();goldens={0:golden}
                if profile=='native-glyphs-RGBA-flex':
                    proof=json.loads((ROOT/'reports/latest/native-preview.json').read_text());assert proof['input_sha256'][str(binary)]==before[str(binary)] and golden==proof['artifacts']['reports/latest/native-preview.png']['sha256']
                elif profile=='native-scroll-clip-point':
                    proof=json.loads((ROOT/'reports/latest/scroll-preview.json').read_text());assert proof['input_sha256'][str(binary)]==before[str(binary)] and golden==proof['artifacts']['reports/latest/scroll-preview.png']['sha256']
                    page=tool('scroll',session=sid,x=0,y=240);ref=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='port');tool('scroll',session=sid,ref=ref,x=0,y=40);_,alternate=capture_png(tool,sid);goldens[1]=hashlib.sha256(alternate).hexdigest();assert goldens[1]!=golden
                elif profile=='native-SVG-paths-use-group':
                    proof=json.loads((ROOT/'reports/latest/vector-preview.json').read_text());assert proof['input_sha256'][str(binary)]==before[str(binary)] and golden==proof['artifacts']['reports/latest/vector-preview.png']['sha256']
                else:
                    decoded=decode_png(png,meta,reconstruct=True);assert len({bytes(decoded['rgba'][i:i+3]) for i in range(0,len(decoded['rgba']),4)})>10000 and len(png)>192*1024
                warmups.append(dict(profile=profile,png_sha256=golden,bytes=len(png),width=width,height=height,correct=True,alternate_camera_PNG_sha256=goldens.get(1)))
                def workflow(track,index):
                    start_rpc=len(client.metrics);before_cpu=cpu_tree(client.proc.pid) if track=='timing' else None;memory=Memory(client.proc.pid,2) if track=='memory' else None
                    if memory:memory.thread.start()
                    try:
                        start=time.perf_counter_ns();camera_correct=True
                        if profile=='native-scroll-clip-point':
                            top,inner=(280,100) if index%2==0 else (240,40);page=tool('scroll',session=sid,x=0,y=top);root_info=json.loads(page['page']['result']);ref=next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='port');inner_info=json.loads(tool('scroll',session=sid,ref=ref,x=0,y=inner)['page']['result']);camera_correct=root_info['top']==top and inner_info['top']==inner
                        meta,data=capture_png(tool,sid);digest=hashlib.sha256(data).hexdigest();correct=camera_correct and digest==goldens[index%2 if profile=='native-scroll-clip-point' else 0] and (meta['width'],meta['height'])==(width,height);elapsed=(time.perf_counter_ns()-start)/1e6
                    finally:
                        memory_result=memory.finish() if memory else None
                    row=dict(profile=profile,track=track,trial=index,correct=correct,elapsed_ms=elapsed,png_bytes=len(data),png_sha256=digest,rpc=client.metrics[start_rpc:],rpc_count=len(client.metrics)-start_rpc,response_bytes=sum(r['response_bytes'] for r in client.metrics[start_rpc:]))
                    if memory:row['memory']=memory_result
                    if before_cpu is not None:
                        after=cpu_tree(client.proc.pid);coverage=before_cpu.keys()==after.keys() and len(after)>=2 and all(before_cpu[n]['created']==after[n]['created'] and after[n]['cpu_s']>=before_cpu[n]['cpu_s'] for n in after);row.update(cpu_before=before_cpu,cpu_after=after,cpu_tree_coverage_met=coverage,tree_cpu_ms=1000*sum(after[n]['cpu_s']-before_cpu[n]['cpu_s'] for n in after) if coverage else None)
                    return row
                for i in range(30):rows.append(workflow('timing',i))
                for i in range(5):rows.append(workflow('memory',i))
                for i in range(5):
                    start=time.perf_counter_ns();samples=[workflow('throughput',i*10+n) for n in range(10)];elapsed=(time.perf_counter_ns()-start)/1e6;batches.append(dict(profile=profile,trial=i,operations=10,correct_operations=sum(r['correct'] for r in samples),elapsed_ms=elapsed,captures_per_second=10000/elapsed,samples=samples))
                tool('session_close',session=sid);sid=None
            finally:
                client.close();cleanup.append(dict(profile=profile,exit_code=client.proc.returncode,clean_exit=client.proc.returncode==0))
            selected=[r for r in rows if r['profile']==profile];timing=[r for r in selected if r['track']=='timing'];memory=[r for r in selected if r['track']=='memory'];bs=[r for r in batches if r['profile']==profile];correct=sum(r['correct'] for r in selected)+sum(b['correct_operations'] for b in bs)
            summary.append(dict(profile=profile,correct_captures=correct,planned_captures=85,timing_trials=len(timing),p50_ms=statistics.median(r['elapsed_ms'] for r in timing),p95_ms=percentile([r['elapsed_ms'] for r in timing],0.95),median_tree_cpu_ms=statistics.median(r['tree_cpu_ms'] for r in timing if r['cpu_tree_coverage_met']),CPU_coverage_trials=sum(r['cpu_tree_coverage_met'] for r in timing),memory_coverage_trials=sum(r['memory']['coverage_met'] for r in memory),median_sampled_peak_tree_RSS_bytes=statistics.median(r['memory']['sampled_peak_tree_rss_bytes'] for r in memory),median_serial_captures_per_second=statistics.median(b['captures_per_second'] for b in bs),median_RPC_count=statistics.median(r['rpc_count'] for r in timing),median_response_bytes=statistics.median(r['response_bytes'] for r in timing),output_and_accounting_eligible=correct==85 and all(r['cpu_tree_coverage_met'] for r in timing) and all(r['memory']['coverage_met'] for r in memory)))
            print(profile,'full capture tracks completed',flush=True)
    finally:server.shutdown();server.server_close();thread.join()
    assert before==pins()
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Rook-only actual Rust PNG capture -> session-bound chunk reads -> bounded client PNG validation and exact golden PNG digest. Rendering capabilities differ from pinned Obscura no-render baseline, so no cross-engine speed/RAM/render win claim.',host=platform.platform(),psutil=psutil.__version__,input_sha256=before,inputs_unchanged=True,notes=['One full warmup excluded per profile. Scene and document reused; no DOM mutations/navigation during retained captures. Scroll profile additionally measures two native AI scroll requests to alternating root/nested coordinates before every capture, validates actual returned offsets and one of two distinct golden PNG digests. One transition at the timing/memory/throughput boundary can be a no-op; requested state/output remain identical. SVG profile paints native paths/strokes/local-use and one group-opacity layer; independent owned preview PNG digest and shape activation are prerequisites. Setup native point activation, base/alternate golden captures are excluded. Setup point click is revision-bound native activation.','30 independent timing/CPU,5 separate memory,5 batches x10 serial captures per profile. Timing includes client IPC/base64/PNG validation/hash; CPU observes owned broker+worker only.','Memory sums sampled full owned trees; not exact peak/PSS. Shared pages may double-count, transient helpers/peaks can be missed. Host not isolated.','No equivalent configured Obscura/Firefox/Chrome render benchmark exists here. Same-font Chrome raster correctness is a separate prerequisite, with one explicit paint-order reference difference.'],warmups=warmups,summary=summary,samples=rows,throughput_batches=batches,cleanup=cleanup)
    out=ROOT/args.output;out.parent.mkdir(exist_ok=True,parents=True);out.write_text(json.dumps(report,indent=2)+'\n');assert all(s['output_and_accounting_eligible'] for s in summary) and all(c['clean_exit'] for c in cleanup)
if __name__=='__main__':main()
