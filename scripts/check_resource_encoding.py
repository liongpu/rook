#!/usr/bin/env python3
"""Owned actual script/module/CSS byte decoding and pre-decoding integrity.

Default is strict. Discovery can retain mismatches against a previous pair;
those reports are not correctness or comparative-performance eligibility.
"""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,gzip,hashlib,html,json,threading,time,urllib.parse
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def ready_expression(url):
    return 'location.href==='+json.dumps(url)+'&&document.documentElement!==null&&document.documentElement.hasAttribute("data-ready")&&document.readyState==="complete"'
def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');parser.add_argument('--output',default='reports/latest/resource-encoding-correctness.json');parser.add_argument('--record-mismatches',action='store_true');args=parser.parse_args();binary=Path(args.binary).resolve();output=Path(args.output);corpus=json.loads((R/'benchmarks/resource-encoding.json').read_text());rows=[];hits=[];signals={};context=None;sid=None
    paths=[Path(__file__),R/'benchmarks/resource-encoding.json',R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',R/'build/encoding-dependencies.json',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urllib.parse.urlsplit(self.path).path;parts=path.split('/');status=200;extra={};case=None
            if len(parts)==4 and parts[1]=='case':
                _,_,engine,index=parts;case=corpus[int(index)];kind=case['kind'];name='main.css' if kind in ['css','inline-css'] else 'main.js';attrs=''
                for k in ['charset','integrity']:
                    if k in case:attrs+=' '+k+'="'+html.escape(case[k],quote=True)+'"'
                if kind=='module':attrs+=' type=module'
                handlers=' onload="events.push(\'load\');document.documentElement.setAttribute(\'data-ready\',\'\')" onerror="events.push(\'error\');document.documentElement.setAttribute(\'data-ready\',\'\')"'
                src='/asset/'+engine+'/'+index+'/'+name;tag='<link rel=stylesheet href="'+src+'"'+attrs+handlers+'>' if kind=='css' else '<script src="'+src+'"'+attrs+handlers+'></script>'
                setup='globalThis.answer=null;globalThis.events=[]'
                if kind=='inline-css':
                    tag='<style'+attrs+'>@import "'+src+'";</style>';setup+=';window.addEventListener("load",()=>{events.push("load");document.documentElement.setAttribute("data-ready","")})'
                markup='<!doctype html><script>'+setup+'</script>'+tag+'<p id=p>Probe</p>';encoding=case['document_encoding'];body=markup.encode('utf-16le' if encoding=='UTF-16LE' else 'utf-16be' if encoding=='UTF-16BE' else 'ascii');mime='text/html;charset='+encoding
            elif len(parts)>=5 and parts[1]=='asset':
                _,_,engine,index=parts[:4];name='/'.join(parts[4:]);case=corpus[int(index)];asset=case['assets'].get(name)
                if asset is None:self.send_error(404);return
                signals.setdefault((engine,index,name),threading.Event()).set()
                if asset.get('after_request'):
                    signal=signals.setdefault((engine,index,asset['after_request']),threading.Event())
                    if not signal.wait(2):self.send_error(504,'Owned request ordering deadline');return
                body=bytes.fromhex(asset['body_hex']);mime=asset['content_type'];extra.update(asset.get('headers',{}));status=asset.get('status',200)
                decoded_digest=hashlib.sha256(body).hexdigest()
                if asset.get('gzip'):body=gzip.compress(body,mtime=0);extra['Content-Encoding']='gzip'
                hits.append(dict(engine=engine,case=case['name'],path=self.path,content_type=mime,representation_sha256=decoded_digest,wire_sha256=hashlib.sha256(body).hexdigest(),status=status))
            else:body=b'';mime='text/plain'
            self.send_response(status);self.send_header('Content-Type',mime);self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)))
            for key,value in extra.items():self.send_header(key,value)
            self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe()
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    readiness_null_root_probe_correct=False
    try:
        client.initialize()
        cs,context=chrome.create('')
        chrome.evaluate(cs,'document.documentElement.remove();true')
        require(chrome.evaluate(cs,ready_expression('about:blank')) is False,'Root-less transitional Chrome document was treated as ready')
        readiness_null_root_probe_correct=True
        chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
        for i,case in enumerate(corpus):
            samples={};expr='[document.characterSet,'+('getComputedStyle(document.getElementById("p")).getPropertyValue("--marker").trim()' if case['kind'] in ['css','inline-css'] else 'globalThis.answer')+',globalThis.events]';expected=[case['document_encoding'],case['expected'],[case.get('event','load')]]
            for engine in ['rook','chrome']:
                url=origin+'/case/'+engine+'/'+str(i)
                if engine=='rook':
                    sid=tool('session_create')['session']
                    try:
                        tool('navigate',session=sid,url=url);ready=tool('wait',session=sid,selector='[data-ready]',timeout_ms=2000)['condition_met'];require(ready,'Native resource event deadline');samples[engine]=json.loads(tool('evaluate',session=sid,source='JSON.stringify('+expr+')')['page']['result'])
                    except Exception as error:samples[engine]={'error':str(error)}
                    finally:tool('session_close',session=sid);sid=None
                else:
                    cs,context=chrome.create('');chrome.call('Page.navigate',dict(url=url),cs)
                    for _ in range(200):
                        if chrome.evaluate(cs,ready_expression(url)):break
                        time.sleep(.01)
                    else:raise RuntimeError('Chrome resource event deadline: '+case['name'])
                    samples[engine]=chrome.evaluate(cs,expr);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
            reference=case.get('chrome_expected',expected);row=dict(name=case['name'],expected=expected,chrome_expected=reference,**samples,native_correct=samples['rook']==expected,chrome_correct=samples['chrome']==reference,shared=expected==reference)
            if 'expected_queries' in case:
                row['query_checks']=[]
                for engine in ['rook','chrome']:
                    queries=sorted(urllib.parse.urlsplit(x['path']).path.rsplit('/',1)[1]+'?'+urllib.parse.urlsplit(x['path']).query for x in hits if x['engine']==engine and x['case']==case['name'] and urllib.parse.urlsplit(x['path']).query)
                    row['query_checks'].append(dict(engine=engine,actual=queries,expected=case['expected_queries'],correct=queries==case['expected_queries']))
            rows.append(row);print(row['name'],row['native_correct'],row['chrome_correct'],flush=True)
    finally:
        if sid:tool('session_close',session=sid)
        client.close()
        if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
        chrome.close();server.shutdown();server.server_close();thread.join();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned actual HTTP classic/module/JSON/CSS decoding, selected codec families/metadata precedence/import environments and integrity before character decoding. Not complete HTML/Encoding/CSS/WPT or production-security conformance, and no performance claim.',discovery_only=args.record_mismatches,input_sha256=before,inputs_unchanged=before==pins(),chrome_version=chrome.version,readiness_null_root_probe_correct=readiness_null_root_probe_correct,requests=hits,results=rows),ensure_ascii=False,indent=2)+'\n')
    require(before==pins(),'Resource encoding inputs changed');require(len(rows)==len(corpus),'Incomplete resource encoding corpus')
    if not args.record_mismatches:require(all(r['native_correct'] and r['chrome_correct'] and all(q['correct'] for q in r.get('query_checks',[])) for r in rows),'Resource encoding mismatch; inspect '+str(output))
    print(dict(cases=len(rows),native_correct=sum(r['native_correct'] for r in rows),chrome_correct=sum(r['chrome_correct'] for r in rows),shared=sum(r['shared'] for r in rows)),flush=True)
if __name__=='__main__':main()
