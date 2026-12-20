#!/usr/bin/env python3
"""Complete upstream URL data through actual Rook MCP/Chrome CDP/Firefox BiDi."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from reference_browser import ReferenceBrowser
from reference_inputs import inputs,require
from verify_url import main as verify
R=Path(__file__).resolve().parents[1]
BODY=b'<!doctype html><title>URL data</title><p id="status">Ready</p>'
def corpus():
    out=[]
    fields=['href','origin','protocol','username','password','host','hostname','port','pathname','search','hash','searchParams']
    for name in ['urltestdata','urltestdata-javascript-only']:
        for i,row in enumerate(json.loads((R/('benchmarks/vendor/wpt-'+name+'.json')).read_text())):
            if not isinstance(row,dict):continue
            expected={'error':'TypeError','canParse':False,'parse':None} if row.get('failure') else {**{k:row[k] for k in fields if k in row},'canParse':True,'parse':row['href']}
            out.append(dict(name=name+':'+str(i),kind='parse',input=row['input'],base=row['base'],fields=[k for k in fields if k in row],expected=expected))
    for property,rows in json.loads((R/'benchmarks/vendor/wpt-setters_tests.json').read_text()).items():
        if property=='comment':continue
        for i,row in enumerate(rows):out.append(dict(name='setters:'+property+':'+str(i),kind='set',input=row['href'],property=property,value=row['new_value'],fields=list(row['expected']),expected=row['expected']))
    return out
def main():
    parser=argparse.ArgumentParser();parser.add_argument('rook');parser.add_argument('--engine',choices=['all','rook','chrome','firefox'],default='all');parser.add_argument('--output',default='reports/latest/url-correctness.json');args=parser.parse_args();verify();declared=json.loads((R/'benchmarks/url-reference-differences.json').read_text())['differences'];owned=json.loads((R/'benchmarks/url-api.json').read_text())['cases'];binary=Path(args.rook).resolve();before=inputs(binary);cases=corpus();rows=[];cleanup=[];requests=[];fatal=None
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):pass
        def do_GET(self):
            requests.append(self.path);self.send_response(200 if self.path=='/url/start' else 404);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(BODY)));self.end_headers();self.wfile.write(BODY)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port)
    try:
        for engine in (['rook','chrome','firefox'] if args.engine=='all' else [args.engine]):
            browser=None
            try:
                browser=ReferenceBrowser(engine,binary,origin)
                for start in range(0,len(cases),16):
                    batch=cases[start:start+16];browser.navigate(origin+'/url/start');wire=[{k:v for k,v in c.items() if k not in ['name','expected']} for c in batch]
                    source='JSON.stringify(('+json.dumps(wire,ensure_ascii=True)+').map(c=>{let result={};try{const base=c.base===null?undefined:c.base;let u=c.kind==="set"?new URL(c.input):new URL(c.input,base);if(c.kind==="set")u[c.property]=c.value;for(const k of c.fields)result[k]=k==="searchParams"?u.searchParams.toString():u[k];}catch(e){result={error:e.name};}if(c.kind==="parse"){try{result.canParse=URL.canParse(c.input,c.base===null?undefined:c.base);const p=URL.parse(c.input,c.base===null?undefined:c.base);result.parse=p===null?null:p.href;}catch(e){result.static_error=e.name;}}return result;}))'
                    values=json.loads(browser.evaluate(source));require(len(values)==len(batch),'URL result batch length')
                    for c,value in zip(batch,values):
                        difference=declared.get(engine,{}).get(c['name']);require(difference is None or difference['standard_expected']==c['expected'],'Reference standard expectation drift');expected=c['expected'] if difference is None else difference['expected'];row=dict(engine=engine,name=c['name'],expected=expected,standard_expected=c['expected'],actual=value,correct=value==expected,matches_standard_expected=value==c['expected'],declared_reference_difference=difference is not None);rows.append(row)
                        if not row['correct']:print('URL MISMATCH',json.dumps(row),flush=True)
                for c in owned:
                    browser.navigate(origin+'/url/start')
                    source='(()=>{const encode=JSON.stringify,errorName=fn=>{try{fn();return "no error";}catch(e){return e.name;}};let value;try{value=(()=>{'+c['source']+'})();}catch(e){value={uncaught:e.name,message:String(e.message)};}return encode(value);})()'
                    value=json.loads(browser.evaluate(source));expected=c.get('reference_expected',{}).get(engine,c['expected']);row=dict(engine=engine,name='owned:'+c['name'],expected=expected,standard_expected=c['expected'],actual=value,correct=value==expected,matches_standard_expected=value==c['expected'],declared_reference_difference=expected!=c['expected'],reference_note=c.get('reference_note'));rows.append(row)
                    if not row['correct']:print('URL OWNED MISMATCH',json.dumps(row),flush=True)
            except Exception as error:fatal=repr(error);print('URL FATAL',engine,fatal,flush=True)
            finally:
                if browser is not None:
                    try:cleanup.append(dict(engine=engine,**browser.close()))
                    except Exception as error:cleanup.append(dict(engine=engine,clean_exit=False,error=repr(error)))
    finally:server.shutdown();server.server_close();thread.join(timeout=2)
    unchanged=inputs(binary)==before;report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Complete unmodified pinned WPT URL parser/JS-only/setter data through original native API adapter; fresh document per16 cases. Not complete WPT/URL/WebIDL/IDNA conformance or browser/security/performance parity.',**before,inputs_unchanged=unchanged,corpus_cases=len(cases)+len(owned),upstream_cases=len(cases),owned_cases=len(owned),fixture_sha256=hashlib.sha256(BODY).hexdigest(),results=rows,cleanup=cleanup,http_requests=requests,fatal_error=fatal)
    path=R/args.output;path.parent.mkdir(parents=True,exist_ok=True);path.write_text(json.dumps(report,indent=2)+'\n');print({e:dict(correct=sum(x['correct'] for x in rows if x['engine']==e),cases=sum(x['engine']==e for x in rows)) for e in ['rook','chrome','firefox']});require(unchanged and fatal is None,'URL inputs/driver failed');require(len(rows)==(len(cases)+len(owned))*(3 if args.engine=='all' else 1) and all(x['correct'] for x in rows),'URL output mismatch; complete report retained');require(all(x['clean_exit'] and x.get('profile_removed',True) for x in cleanup),'URL browser cleanup failed')
if __name__=='__main__':main()
