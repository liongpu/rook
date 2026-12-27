#!/usr/bin/env python3
"""Owned HTTP ES module graph/default/async contracts on native MCP and Chrome."""
import argparse,datetime,hashlib,json,sys,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');parser.add_argument('--corpus',default='benchmarks/modules.json');parser.add_argument('--output',default='reports/latest/modules-correctness.json');parser.add_argument('--scope',default='owned actual HTTP static/dynamic module graphs, TLA/lifecycle/cache/cors and native controls; not full HTML/WebIDL/WPT or performance');args=parser.parse_args()
    binary=(ROOT/args.binary).resolve();corpus=ROOT/args.corpus;cases=json.loads(corpus.read_text());rows=[];captures=[];lock=threading.Lock()
    paths=[Path(__file__),corpus,ROOT/'scripts/mcp_client.py',ROOT/'scripts/chrome_pipe.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    def inputs():return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before=inputs()
    def expand(text):return text.replace('__ORIGIN__',a).replace('__OTHER__',b)
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urlsplit(self.path).path;parts=path.split('/',3)
            if len(parts)!=4 or parts[1]!='case':self.send_error(404);return
            case=cases[int(parts[2])];route='/'+parts[3];spec=case.get('files',{}).get(route)
            with lock:captures.append({'case':case['name'],'route':route,'origin':self.headers.get('Origin'),'server':'A' if self.server.server_port==servers[0].server_port else 'B'})
            if route=='/index.html':
                content='<p id=anchor>Fixture</p><script>globalThis.result=null;globalThis.seq=[];function done(value){result=value;document.body.setAttribute("data-ready","1")}</script>'+case['html']
                if case.get('head'):
                    content='<!doctype html><html><head><script>globalThis.result=null;globalThis.seq=[];function done(value){result=value;document.body.setAttribute("data-ready","1")}</script>'+case['head']+'</head><body>'+case['html']+'</body></html>'
                spec={'source':content,'mime':'text/html;charset=utf-8'}
            if spec is None:self.send_error(404);return
            if isinstance(spec,str):spec={'source':spec}
            if spec.get('delay'):time.sleep(spec['delay'])
            data=expand(spec.get('source','')).encode();self.send_response(spec.get('status',200));self.send_header('Content-Type',spec.get('mime','text/javascript;charset=utf-8'))
            if spec.get('cors'):self.send_header('Access-Control-Allow-Origin',expand(spec['cors']))
            if spec.get('credentials'):self.send_header('Access-Control-Allow-Credentials','true')
            if spec.get('location'):self.send_header('Location',expand(spec['location']))
            self.send_header('Content-Length',str(len(data)));self.end_headers()
            try:self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):pass
    servers=[ThreadingHTTPServer(('127.0.0.1',0),Handler) for _ in range(2)];threads=[threading.Thread(target=s.serve_forever,daemon=True) for s in servers]
    for t in threads:t.start()
    a,b=[f'http://127.0.0.1:{s.server_port}' for s in servers];client=McpClient([str(binary),'mcp','--allow-loopback-origin',a,'--allow-loopback-origin',b]);chrome=None
    def tool(name,**params):return json.loads(client.tool('rook_'+name,params))
    try:
        client.initialize();session=tool('session_create')['session'];chrome=ChromePipe()
        for index,case in enumerate(cases):
            for engine in ['rook','chrome']:
                context=None;start=len(captures)
                try:
                    url=a+f'/case/{index}/index.html'
                    if engine=='rook':
                        response=tool('navigate',session=session,url=url)
                        if case.get('action'):
                            ref=next(n['ref'] for n in response['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');tool('click',session=session,ref=ref)
                        if not tool('wait',session=session,selector='[data-ready]',timeout_ms=2000)['condition_met']:raise RuntimeError('module case did not settle')
                        actual=json.loads(tool('evaluate',session=session,source='JSON.stringify(result)')['page']['result'])
                    else:
                        target,context=chrome.create('');chrome.call('Page.navigate',{'url':url},target)
                        deadline=time.monotonic()+4;clicked=False
                        while True:
                            if case.get('action') and not clicked and chrome.evaluate(target,'!!document.getElementById("go")'):
                                chrome.evaluate(target,'document.getElementById("go").click()');clicked=True
                            if chrome.evaluate(target,'!!document.querySelector("[data-ready]")'):break
                            if time.monotonic()>deadline:raise RuntimeError('Chrome module case did not settle')
                            time.sleep(.01)
                        actual=chrome.evaluate(target,'result')
                    expected=case.get('expected_by_engine',{}).get(engine,case['expected']);correct=actual==expected
                    with lock:trace=captures[start:].copy()
                    expected_counts=case.get('request_counts_by_engine',{}).get(engine,case.get('request_counts',{}))
                    counts={route:sum(r['route']==route for r in trace) for route in expected_counts}
                    expected_origins=case.get('request_origins',{})
                    origins={route:[r['origin'] for r in trace if r['route']==route] for route in expected_origins}
                    expected_origins={route:[expand(value) if isinstance(value,str) else value for value in values] for route,values in expected_origins.items()}
                    correct=correct and counts==expected_counts and origins==expected_origins
                except Exception as error:actual={'exception':str(error)};correct=False;expected=case['expected'];counts={};trace=[]
                finally:
                    if context:chrome.call('Target.disposeBrowserContext',{'browserContextId':context})
                rows.append({'name':case['name'],'engine':engine,'actual':actual,'expected':expected,'request_counts':counts,'expected_request_counts':case.get('request_counts_by_engine',{}).get(engine,case.get('request_counts',{})),'transport_reference_difference':case.get('transport_reference_difference'),'reference_note':case.get('reference_note'),'trace':trace,'request_origins_expected':case.get('request_origins',{}),'correct':correct})
                if not correct:print(engine,case['name'],json.dumps(actual,ensure_ascii=False),counts,flush=True)
        tool('session_close',session=session)
    finally:
        client.close()
        if chrome:chrome.close()
        for s in servers:s.shutdown();s.server_close()
        for t in threads:t.join(2)
    if inputs()!=before:raise RuntimeError('module correctness inputs changed')
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':args.scope,'input_sha256':before,'inputs_unchanged':True,'chrome_version':chrome.version,'results':rows}
    (ROOT/args.output).write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n');print({e:sum(r['correct'] for r in rows if r['engine']==e) for e in ['rook','chrome']},flush=True)
    if not all(r['correct'] for r in rows):raise SystemExit(1)
if __name__=='__main__':main()
