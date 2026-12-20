#!/usr/bin/env python3
"""Owned fragment corpus: real Rook IPC and independent Chrome output oracle."""
import argparse
import datetime
import hashlib
from html.parser import HTMLParser
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile
import threading
import time
from urllib.parse import urlsplit,parse_qs
ROOT=Path(__file__).resolve().parents[1]
CHROME=Path('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome')


def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary',nargs='?',default='target/release/rook');parser.add_argument('--chrome',action='store_true');parser.add_argument('--corpus',default='benchmarks/dom-fragments.json');parser.add_argument('--output',default='reports/latest/fragments-correctness.json');parser.add_argument('--skip-extra',action='store_true');args=parser.parse_args()
    binary=Path(args.binary).resolve();case_bytes=(ROOT/args.corpus).read_bytes();cases=json.loads(case_bytes);hits=[]
    capacity_manifest=ROOT/'benchmarks/dom-capacity.json'
    limit=json.loads(capacity_manifest.read_text())['node_limit']
    for case in cases:
        assert set(case.get('expected_by_engine',{}))<=set(['chrome'])
        if case.get('expected_by_engine'):assert case.get('reference_note')
    def inputs():
        data={'cases_sha256':hashlib.sha256((ROOT/args.corpus).read_bytes()).hexdigest(),'harness_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'executables_sha256':{n:hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']}}
        data['input_sha256']={str(capacity_manifest):hashlib.sha256(capacity_manifest.read_bytes()).hexdigest()}
        if args.chrome:
            paths=[CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
            data['chrome_code_sha256']={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths if p.is_file()}
        return data
    before=inputs();assert before['cases_sha256']==hashlib.sha256(case_bytes).hexdigest()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urlsplit(self.path)
            if path.path=='/probe.js':hits.append('probe');self.send_response(200);self.send_header('Content-Type','text/javascript');self.end_headers();self.wfile.write(b'globalThis.fragmentBad=true');return
            case=cases[int(parse_qs(path.query).get('index',['0'])[0])]
            source='JSON.stringify((()=>{'+case['source']+'})())';encoded=json.dumps(source).replace('<','\\u003c')
            script='<script>let result;try{result=(0,eval)('+encoded+')}catch(error){result=JSON.stringify({exception:String(error)})}window.addEventListener("load",()=>setTimeout(()=>{const p=document.createElement("pre");p.id="rook-fragment-oracle";p.textContent=result;let root=document.documentElement;if(!root){root=document.createElement("html");document.appendChild(root)}root.appendChild(p)},50));</script>'
            if case.get('after_load'):
                # Focus dispatch requires an active document after rendering. The
                # native Rook evaluate also runs after load, never in the parser.
                script='<script>window.addEventListener("load",()=>setTimeout(()=>{document.body.offsetHeight;if(!document.hasFocus())throw new Error("Chrome focus oracle document is inactive");let result;try{result=(0,eval)('+encoded+')}catch(error){result=JSON.stringify({exception:String(error)})}const p=document.createElement("pre");p.id="rook-fragment-oracle";p.textContent=result;document.documentElement.appendChild(p)},50));</script>'
            body=('<!doctype html><html><head></head><body>'+case['html']+script+'</body></html>').encode()
            self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    class Output(HTMLParser):
        def __init__(self):super().__init__();self.capture=False;self.parts=[]
        def handle_starttag(self,tag,attrs):
            if tag=='pre' and dict(attrs).get('id')=='rook-fragment-oracle':self.capture=True
        def handle_endtag(self,tag):
            if tag=='pre':self.capture=False
        def handle_data(self,data):
            if self.capture:self.parts.append(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    proc=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    seq=0;rows=[];version=None
    def call(method,**params):
        nonlocal seq
        seq+=1;proc.stdin.write((json.dumps({'id':seq,'method':method,'params':params})+'\n').encode());proc.stdin.flush()
        if not select.select([proc.stdout],[],[],20)[0]:raise RuntimeError('Rook IPC timeout')
        reply=json.loads(proc.stdout.readline(512*1024));assert reply['id']==seq,reply
        if not reply['ok']:raise RuntimeError(reply)
        return reply['result']
    try:
        session=call('session.create')['session']
        for case in cases:
            try:
                call('load',session=session,url=origin+'/',html=case['html'])
                actual=json.loads(call('evaluate',session=session,source='JSON.stringify((()=>{'+case['source']+'})())')['page']['result']);correct=actual==case['expected']
            except (RuntimeError,ValueError,KeyError) as error:actual={'exception':str(error)};correct=False
            rows.append({'engine':'rook','name':case['name'],'expected':case['expected'],'standard_expected':None if case.get('rook_policy') else case['expected'],'actual':actual,'correct':correct,'matches_standard_expected':None if case.get('rook_policy') else actual==case['expected']})
            if not correct:print('ROOK FAIL',case['name'],json.dumps(actual,ensure_ascii=False),flush=True)
        if not args.skip_extra:
            # No API call between load and click: the ref survives in the broker,
            # but native revision validation must reject an idle fragment mutation.
            loaded=call('load',session=session,url=origin+'/',html='<div id=box><button id=button>Old</button></div><script>setTimeout(()=>document.getElementById("box").innerHTML=\'<button id="button" onclick="globalThis.fragmentAction=1">New</button>\',100)</script>')
            old=next(node['ref'] for node in loaded['page']['snapshot']['nodes'] if node['attributes'].get('id')=='button');time.sleep(.25)
            rejected=False
            try:call('click',session=session,ref=old)
            except RuntimeError as error:rejected='changed' in str(error) or 'stale' in str(error)
            fresh=call('snapshot',session=session);ref=next(node['ref'] for node in fresh['page']['snapshot']['nodes'] if node['attributes'].get('id')=='button');call('click',session=session,ref=ref)
            action=call('evaluate',session=session,source='String(fragmentAction)')['page']['result']
            rows.append({'engine':'rook','name':'idle-fragment-stale-ref-and-recovery','expected':True,'actual':rejected and action=='1','correct':rejected and action=='1'})
            first=limit//2
            call('evaluate',session=session,source=f'document.getElementById("box").innerHTML="<br>".repeat({first});void 0')
            quota=False
            try:call('evaluate',session=session,source=f'document.getElementById("box").innerHTML="<br>".repeat({limit-first});void 0')
            except RuntimeError as error:quota='limit' in str(error)
            call('load',session=session,url=origin+'/',html='<p>Recovered</p>')
            rows.append({'engine':'rook','name':'native-fragment-quota-and-realm-recovery','expected':True,'actual':quota,'correct':quota})
        call('session.close',session=session);proc.stdin.close();assert proc.wait(timeout=5)==0
        assert not hits,('inert scripts reached network',hits)
        if args.chrome:
            version=subprocess.check_output([str(CHROME),'--version'],text=True,timeout=5).strip();(ROOT/'target').mkdir(exist_ok=True)
            for index,case in enumerate(cases):
                with tempfile.TemporaryDirectory(prefix='fragment-chrome-',dir=ROOT/'target') as profile:
                    command=[str(CHROME),'--headless','--no-first-run','--no-default-browser-check','--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--user-data-dir='+profile,'--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--virtual-time-budget=150','--dump-dom',origin+'/case?index='+str(index)]
                    chrome=subprocess.Popen(command,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
                    try:stdout,stderr=chrome.communicate(timeout=20)
                    except subprocess.TimeoutExpired as error:
                        failure=dict(corpus=args.corpus,case=case['name'],kind='owned Chrome dump-dom deadline',command=command,partial_stdout=(error.output or b'')[-65536:].decode(errors='replace'),partial_stderr=(error.stderr or b'')[-8192:].decode(errors='replace'))
                        (ROOT/'target/fragment-reference-failure.json').write_text(json.dumps(failure,indent=2)+'\n');raise
                    finally:
                        try:os.killpg(chrome.pid,signal.SIGKILL)
                        except ProcessLookupError:pass
                        chrome.wait()
                    output=Output();output.feed(stdout.decode(errors='replace'))
                    expected=case.get('expected_by_engine',{}).get('chrome',case['expected'])
                    try:actual=json.loads(''.join(output.parts));correct=chrome.returncode==0 and actual==expected
                    except ValueError:actual={'output':''.join(output.parts),'stderr':stderr[-1500:].decode(errors='replace')};correct=False
                    rows.append({'engine':'chrome','name':case['name'],'chrome_returncode':chrome.returncode,'chrome_stderr_tail':stderr[-1500:].decode(errors='replace') if chrome.returncode else '', 'expected':expected,'standard_expected':None if case.get('rook_policy') else case['expected'],'actual':actual,'correct':correct,'matches_standard_expected':None if case.get('rook_policy') else actual==case['expected'],'declared_reference_difference':case.get('reference_note')})
                    if not correct:
                        (ROOT/'target/fragment-reference-exit-failure.json').write_text(json.dumps(dict(corpus=args.corpus,case=case['name'],command=command,exit_code=chrome.returncode,expected=expected,actual=actual,stderr_tail=stderr[-8192:].decode(errors='replace')),indent=2)+'\n')
                        print('CHROME ORACLE MISMATCH',case['name'],'exit',chrome.returncode,json.dumps(actual,ensure_ascii=False),flush=True)
            assert not hits,('inert corpus scripts reached network',hits)
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
        server.shutdown();server.server_close();thread.join()
    after=inputs();unchanged=before==after
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned Web API corpus, real Rook broker/OS sandbox, optional fresh-profile Chrome output reference; not performance or full conformance','corpus':args.corpus,'shared_expectation_cases':sum(not case.get('expected_by_engine') for case in cases),'declared_engine_differences':{case['name']:{'standard_expected':None if case.get('rook_policy') else case['expected'],'observed_reference_expected':case['expected_by_engine'],'note':case['reference_note']} for case in cases if case.get('expected_by_engine')},'rook_fragment_extras':not args.skip_extra,'chrome_version':version,'sandbox_disabled':False,'rook_policy_cases':sum(bool(case.get('rook_policy')) for case in cases),'chrome_after_load_cases':sum(bool(case.get('after_load')) for case in cases),'corpus_cases':len(cases),**before,'inputs_unchanged':unchanged,'inputs_after_if_changed':after if not unchanged else None,'inert_script_network_requests':len(hits),'results':rows}
    path=ROOT/args.output;path.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    summary={e:{'correct':sum(row['correct'] for row in rows if row['engine']==e),'cases':sum(row['engine']==e for row in rows),'matches_standard_expected':sum(row.get('matches_standard_expected',row['correct']) is True for row in rows if row['engine']==e)} for e in ['rook','chrome'] if any(row['engine']==e for row in rows)}
    print(json.dumps(summary,indent=2))
    if not unchanged:raise SystemExit('Fragment test inputs changed during execution; report is ineligible')
    if not all(row['correct'] for row in rows):raise SystemExit(1)

if __name__=='__main__':main()
