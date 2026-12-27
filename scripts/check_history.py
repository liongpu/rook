#!/usr/bin/env python3
"""Owned HTTP same-document history contracts through three native APIs."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from reference_browser import ReferenceBrowser
from reference_inputs import inputs,require
R=Path(__file__).resolve().parents[1]
BODY=b'<!doctype html><title>History</title><p id="status">Ready</p><a id="link" href="#linked">Link</a>'
def main():
    parser=argparse.ArgumentParser();parser.add_argument('rook');parser.add_argument('--engine',choices=['all','rook','chrome','firefox'],default='all');parser.add_argument('--output',default='reports/latest/history-correctness.json');args=parser.parse_args();binary=Path(args.rook).resolve();cases=json.loads((R/'benchmarks/history.json').read_text())['cases'];before=inputs(binary);rows=[];cleanup=[];requests=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):pass
        def do_GET(self):
            requests.append(dict(path=self.path,cookie=self.headers.get('Cookie'),user_agent=self.headers.get('User-Agent')))
            body=BODY if self.path=='/history/start' else b'Not a history document'
            self.send_response(200 if self.path=='/history/start' else 404);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port)
    try:
        for engine in (['rook','chrome','firefox'] if args.engine=='all' else [args.engine]):
            for case in cases:
                browser=None;row=dict(engine=engine,name=case['name'],expected=case.get('reference_expected',{}).get(engine,case['expected']),standard_expected=case['expected'],declared_reference_difference=case.get('reference_note'),correct=False)
                try:
                    browser=ReferenceBrowser(engine,binary,origin);browser.navigate(origin+'/history/start')
                    setup='globalThis.__history_done=false;globalThis.__history_value=null;(()=>{const ORIGIN='+json.dumps(origin)+',path=()=>location.href.slice(ORIGIN.length),errorName=fn=>{try{fn();return "no error";}catch(e){return e.name;}},finish=value=>{globalThis.__history_value=value;globalThis.__history_done=true;};try{const result=(()=>{'+case['source']+'})();'+('' if case['asynchronous'] else 'finish(result);')+'}catch(e){finish({uncaught:e.name,message:String(e.message)});}})();'
                    browser.evaluate(setup);deadline=time.monotonic()+2
                    while True:
                        state=json.loads(browser.evaluate('JSON.stringify([globalThis.__history_done,globalThis.__history_value])'))
                        if state[0]:break
                        require(time.monotonic()<deadline,'Owned history completion deadline');time.sleep(.002)
                    row.update(actual=state[1],correct=state[1]==row['expected'],matches_standard_expected=state[1]==case['expected'],version=browser.metadata)
                except Exception as error:row['error']=repr(error)
                finally:
                    if browser is not None:
                        try:cleanup.append(dict(engine=engine,name=case['name'],**browser.close()))
                        except Exception as error:cleanup.append(dict(engine=engine,name=case['name'],clean_exit=False,error=repr(error)))
                rows.append(row)
                if not row['correct']:print('HISTORY MISMATCH',json.dumps(row),flush=True)
    finally:server.shutdown();server.server_close();thread.join(timeout=2)
    unchanged=inputs(binary)==before
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned actual HTTP same-document state/clone/coercion/Location/hash/traversal/realm contracts. Fresh browser/profile per case. Not joint/cross-document history, BFCache, full structured-clone platform serialization, WPT or performance/security parity.',**before,inputs_unchanged=unchanged,fixture_bytes=len(BODY),fixture_sha256=hashlib.sha256(BODY).hexdigest(),results=rows,cleanup=cleanup,http_requests=requests)
    path=R/args.output;path.parent.mkdir(parents=True,exist_ok=True);path.write_text(json.dumps(report,indent=2)+'\n');print({engine:dict(correct=sum(x['correct'] for x in rows if x['engine']==engine),cases=sum(x['engine']==engine for x in rows)) for engine in ['rook','chrome','firefox']},flush=True);require(unchanged,'History inputs changed during checks');require(all(x['correct'] for x in rows),'History output mismatch; complete report retained');require(all(x['clean_exit'] and x.get('profile_removed',True) for x in cleanup),'History browser cleanup failed')
if __name__=='__main__':main()
