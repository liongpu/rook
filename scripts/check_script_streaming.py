#!/usr/bin/env python3
"""Actual HTTP large-bundle correctness and AI journey, with Chrome references.

This is correctness evidence, not a speed comparison or complete library support.
"""
import sys
sys.dont_write_bytecode = True
import argparse, base64, datetime, gzip, hashlib, json, threading, time, urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from chrome_pipe import ChromePipe, CHROME
from mcp_client import McpClient, McpToolError
R = Path(__file__).resolve().parents[1]
LIMIT = 2*1024*1024
def require(ok, message):
    if not ok: raise RuntimeError(message)
def padded(code, size, scalar='x'):
    prefix=code.encode(); unit=scalar.encode(); count=(size-len(prefix)-4)//len(unit)
    body=prefix+b'/*'+unit*count+b'*/'
    return body+b' '*(size-len(body))
def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');parser.add_argument('--output',default='reports/latest/script-streaming.json');args=parser.parse_args()
    binary=Path(args.binary).resolve();output=Path(args.output);bundle=(R/'benchmarks/vendor/lodash-4.18.1.js').read_bytes()
    digest='sha256-'+base64.b64encode(hashlib.sha256(bundle).digest()).decode()
    assets={'classic.js':padded('globalThis.answer="large";',100_000), 'exact.js':padded('globalThis.answer="exact";',LIMIT), 'over.js':padded('globalThis.answer="wrong";',LIMIT+1), 'escape.js':padded('globalThis.answer="escaped";',900_000,'\0'), 'unicode.js':padded('globalThis.answer="Unicode 🦀";',900_000,'🦀'), 'main.js':padded('import {value} from "./child.js";globalThis.answer=value;',800_000), 'child.js':padded('export const value="module graph";',800_000), 'json.js':padded('import data from "./data.json" with {type:"json"};globalThis.answer=data.value;',700_000), 'data.json':json.dumps({'value':'JSON module','padding':'x'*800_000}).encode(), 'lodash.js':bundle, 'lodash-gzip.js':bundle, 'legacy.js':b'globalThis.answer="\xe6";/*'+b'\x80'*200_000+b'*/', 'cookie1.js':padded('globalThis.cookieLoaded=(globalThis.cookieLoaded||0)+1;',1500_000), 'cookie2.js':padded('globalThis.cookieLoaded=(globalThis.cookieLoaded||0)+1;',1500_000)}
    lodash='JSON.stringify([_.VERSION,_.sortBy([{n:3},{n:1},{n:2}],"n").map(x=>x.n),_.get({a:{b:7}},"a.b"),_.cloneDeep({x:[1,2]}).x])'
    cases=[dict(name='classic-100KB',tag='<script src=/classic.js></script>',expected='large'),dict(name='classic-exact-2MiB',tag='<script src=/exact.js></script>',expected='exact'),dict(name='worst-JSON-escaping',tag='<script src=/escape.js></script>',expected='escaped'),dict(name='unicode-scalar-boundaries',tag='<script src=/unicode.js></script>',expected='Unicode 🦀'),dict(name='defer-large',tag='<script defer src=/classic.js></script>',expected='large'),dict(name='async-large',tag='<script async src=/classic.js></script>',expected='large'),dict(name='module-large-graph',tag='<script type=module src=/main.js></script>',expected='module graph'),dict(name='JSON-module-large',tag='<script type=module src=/json.js></script>',expected='JSON module'),dict(name='legacy-decoded-source-over-old-frame',tag='<script src=/legacy.js></script>',expected='æ'),dict(name='upstream-lodash',tag='<script src=/lodash.js></script>',expression=lodash,expected='["4.18.1",[1,2,3],7,[1,2]]'),dict(name='upstream-lodash-gzip-SRI',tag='<script src=/lodash-gzip.js integrity="'+digest+'"></script>',expression=lodash,expected='["4.18.1",[1,2,3],7,[1,2]]'),dict(name='upstream-lodash-bad-SRI',tag='<script src=/lodash.js integrity="sha256-bm8=" onerror="globalThis.answer=\'rejected\'"></script>',expected='rejected')]
    rows=[];authority=[];hits=[];receipts=[];context=None;sid=None;cookie_seen=[threading.Event(),threading.Event()];release=threading.Event()
    paths=[Path(__file__),R/'scripts/chrome_pipe.py',R/'scripts/mcp_client.py',R/'build/script-fixtures.json',R/'scripts/verify_script_fixtures.py',R/'benchmarks/vendor/lodash-4.18.1.js',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urllib.parse.urlsplit(self.path).path;hits.append(dict(path=path,cookie=self.headers.get('Cookie')));mime='text/javascript;charset=utf-8';extra={};name=path.lstrip('/')
            if path.startswith('/case/'):
                case=cases[int(path.split('/')[-1])];body=('<!doctype html><script>globalThis.answer=null;globalThis.done=false;window.addEventListener("load",()=>{done=true;document.documentElement.setAttribute("data-ready","")})</script>'+case['tag']+'<p>Streaming</p>').encode();mime='text/html;charset=utf-8'
            elif path=='/form':
                body=b'<!doctype html><script src=/lodash.js></script><form method=post action=/receipt><input id=q name=q><input id=result name=result type=hidden><button id=go>Submit</button></form><script>document.getElementById("go").addEventListener("click",()=>{document.getElementById("result").value=_.uniq(_.sortBy(document.getElementById("q").value.split(","))).join(",")})</script>';mime='text/html';extra['Set-Cookie']='stream=owned; Path=/; SameSite=Lax'
            elif path=='/blank':body=b'<!doctype html><p>Fresh</p>';mime='text/html'
            elif name in assets:
                if name.startswith('cookie'):
                    cookie_seen[0 if name=='cookie1.js' else 1].set();require(release.wait(3),'Cookie stress fixture gate expired')
                body=assets[name]
                if name=='data.json':mime='application/json'
                if name=='legacy.js':mime='text/javascript;charset=windows-1252'
                if name=='lodash-gzip.js':body=gzip.compress(body,mtime=0);extra['Content-Encoding']='gzip'
            else:self.send_error(404);return
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)));self.send_header('Cache-Control','no-store')
            for k,v in extra.items():self.send_header(k,v)
            self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
        def do_POST(self):
            body=self.rfile.read(int(self.headers['Content-Length']));receipts.append(dict(path=self.path,body=body.decode(),origin=self.headers.get('Origin'),cookie=self.headers.get('Cookie')));data=b'<!doctype html><p id=receipt>Accepted</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);chrome=ChromePipe()
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def ev(source):return tool('evaluate',session=sid,source=source)['page']['result']
    def check(name,actual,expected=True):
        row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);authority.append(row);print(name,row['correct'],flush=True);require(row['correct'],row)
    try:
        client.initialize()
        for index,case in enumerate(cases):
            samples={};expression=case.get('expression','globalThis.answer')
            for engine in ['rook','chrome']:
                url=origin+'/case/'+engine+'/'+str(index)
                if engine=='rook':
                    sid=tool('session_create')['session']
                    try:
                        tool('navigate',session=sid,url=url);require(tool('wait',session=sid,selector='[data-ready]',timeout_ms=2000)['condition_met'],'Native large script completion deadline');samples[engine]=ev(expression)
                    finally:tool('session_close',session=sid);sid=None
                else:
                    cs,context=chrome.create('');chrome.call('Page.navigate',dict(url=url),cs)
                    for _ in range(300):
                        if chrome.evaluate(cs,'location.href==='+json.dumps(url)+'&&globalThis.done===true'):break
                        time.sleep(.01)
                    else:raise RuntimeError('Chrome bundle completion deadline')
                    samples[engine]=chrome.evaluate(cs,expression);chrome.call('Target.disposeBrowserContext',dict(browserContextId=context));context=None
            row=dict(name=case['name'],expected=case['expected'],**samples,correct=all(v==case['expected'] for v in samples.values()));rows.append(row);print(case['name'],row['correct'],flush=True);require(row['correct'],row)
        sid=tool('session_create')['session'];tool('navigate',session=sid,url=origin+'/form')
        snapshot=tool('snapshot',session=sid)['page']['snapshot'];nodes=snapshot['nodes'];field=next(n['ref'] for n in nodes if n['attributes'].get('id')=='q')
        tool('fill',session=sid,ref=field,value='3,1,2,1');snapshot=tool('snapshot',session=sid)['page']['snapshot'];button=next(n['ref'] for n in snapshot['nodes'] if n['attributes'].get('id')=='go');tool('click',session=sid,ref=button)
        check('AI-native-snapshot-fill-click-POST-with-real-bundle',urllib.parse.parse_qs(receipts[-1]['body']),{'q':['3,1,2,1'],'result':['1,2,3']});check('AI-form-origin-and-cookie',[receipts[-1]['origin'],receipts[-1]['cookie']],[origin,'stream=owned'])
        tool('navigate',session=sid,url=origin+'/blank');ev('globalThis.cookieLoaded=0;for(const name of ["cookie1.js","cookie2.js"]){const s=document.createElement("script");s.src="/"+name;s.onload=()=>{if(cookieLoaded===2)document.documentElement.setAttribute("data-ready","")};document.body.append(s)}')
        require(all(e.wait(2) for e in cookie_seen),'Both concurrent bulk responses must be pending');release.set();check('cookie-RPC-controls-during-bulk-response',ev('let good=0;for(let i=0;i<12;i++){document.cookie="stream=owned; Path=/";if(document.cookie.includes("stream=owned"))good++}String(good)'),'12');require(tool('wait',session=sid,selector='[data-ready]',timeout_ms=2000)['condition_met'],'Bulk/cookie lane deadlock');check('both-concurrent-large-scripts-completed',ev('String(cookieLoaded)'),'2')
        tool('navigate',session=sid,url=origin+'/blank');ev('globalThis.answer="unchanged";globalThis.events=[];const s=document.createElement("script");s.src="/over.js";s.onerror=()=>{events.push("error");document.documentElement.setAttribute("data-ready","")};document.body.append(s)');require(tool('wait',session=sid,selector='[data-ready]',timeout_ms=2000)['condition_met'],'Oversized source rejection callback');check('2MiB-plus-one-rejects-and-preserves-realm',ev('JSON.stringify([answer,events,21*2])'),'["unchanged",["error"],42]')
        loaded=tool('load',session=sid,url=origin+'/blank',html='<script src=/exact.js></script>'*4);check('exact-8MiB-page-script-budget-accepted',ev('answer'),'exact')
        loaded=tool('load',session=sid,url=origin+'/blank',html='<script src=/exact.js></script>'*4+'<script src=/classic.js></script>');check('page-source-over-8MiB-fails-resource',any('budget' in w for w in loaded['page']['warnings']) and ev('answer')=='exact')
        failed=False
        try:ev('/*'+'x'*(64*1024)+'*/')
        except McpToolError:failed=True
        check('AI-evaluate-still-limited-to-64KiB',failed);tool('navigate',session=sid,url=origin+'/blank');check('AI-source-limit-fresh-document-recovers',ev('21*2'),'42');tool('session_close',session=sid);sid=None
    finally:
        release.set()
        if sid:
            try:tool('session_close',session=sid)
            except Exception:pass
        client.close()
        if context:chrome.call('Target.disposeBrowserContext',dict(browserContextId=context))
        chrome.close();server.shutdown();server.server_close();thread.join();output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned actual HTTP large classic/defer/async/module/JSON/charset/gzip/SRI and unmodified pinned Lodash with AI form POST and concurrent bulk/cookie controls; no performance, complete WebIDL/library or production-isolation claim.',input_sha256=before,inputs_unchanged=before==pins(),chrome_version=chrome.version,asset_bytes={k:len(v) for k,v in assets.items()},results=rows,authority=authority,requests=hits,receipts=receipts),ensure_ascii=False,indent=2)+'\n')
    require(before==pins(),'Streaming inputs changed');require(len(rows)==len(cases) and len(authority)==9,'Streaming suite incomplete');print(dict(shared_cases=len(rows),authority_checks=len(authority)),flush=True)
if __name__=='__main__':main()
