#!/usr/bin/env python3
"""Native batch-mutation refs, quota invalidation and inserted-policy checks."""
import argparse
import datetime
import hashlib
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import json
from pathlib import Path
import select
import subprocess
import threading
import time
ROOT=Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', nargs='?', type=Path, default=Path('target/release/rook'))
    parser.add_argument('--output', type=Path, default=ROOT/'reports/latest/mutations-isolation.json')
    args = parser.parse_args()
    binary=args.rook.resolve();hits=[];rows=[]
    def inputs():return {'harness_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'executables_sha256':{name:hashlib.sha256((binary.parent/name).read_bytes()).hexdigest() for name in ['rook','rook-worker']}}
    before=inputs()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            hits.append(self.path);self.send_response(200);self.send_header('Content-Type','text/javascript');self.end_headers();self.wfile.write(b'globalThis.unexpectedMutationScript=1')
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    proc=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE);seq=0
    def call(method,ok=True,**params):
        nonlocal seq
        seq+=1;proc.stdin.write((json.dumps({'id':seq,'method':method,'params':params})+'\n').encode());proc.stdin.flush()
        assert select.select([proc.stdout],[],[],15)[0],('API timeout',method)
        reply=json.loads(proc.stdout.readline(512*1024));assert reply['id']==seq and reply['ok']==ok,reply
        return reply.get('result',reply)
    def check(name,actual,expected=True):
        rows.append({'name':name,'actual':actual,'expected':expected,'correct':actual==expected});assert actual==expected,rows[-1]
    def ref(page):return next(node['ref'] for node in page['page']['snapshot']['nodes'] if node['attributes'].get('id')=='button')
    try:
        session=call('session.create')['session']
        for method in ['prepend','append','replaceChildren','before','after','replaceWith','replaceChild']:
            expression={'prepend':'q.prepend(button)','append':'q.append(button)','replaceChildren':'q.replaceChildren(button)','before':'q.before(button)','after':'q.after(button)','replaceWith':'q.replaceWith(button)','replaceChild':'document.body.replaceChild(button,q)'}[method]
            html='<div id=p><button id=button onclick="globalThis.mutationClicked=1">Go</button></div><div id=q></div><script>setTimeout(()=>{const q=document.getElementById("q"),button=document.getElementById("button");Object.defineProperty(button,"parentNode",{get(){throw Error("forged")}});'+expression+'},100)</script>'
            loaded=call('load',session=session,url=origin+'/',html=html);old=ref(loaded);time.sleep(.25)
            rejected=call('click',ok=False,session=session,ref=old);assert 'stale' in str(rejected) or 'changed' in str(rejected),rejected
            fresh=call('snapshot',session=session);call('click',session=session,ref=ref(fresh));actual=call('evaluate',session=session,source='String(mutationClicked)')['page']['result'];check('idle-'+method+'-native-stale-ref-and-recovery',actual,'1')
        call('load',session=session,url=origin+'/',html='<div id=p>Keep</div>')
        failed=call('evaluate',ok=False,session=session,source='try{document.getElementById("p").prepend(...Array(4097).fill(""))}catch{};globalThis.afterQuota=true')
        check('argument-count-quota-cannot-be-caught','limit exceeded' in str(failed));call('snapshot',ok=False,session=session);call('load',session=session,html='<p>Fresh</p>');check('quota-new-realm-recovers',call('evaluate',session=session,source='40+2')['page']['result'],'42')
        call('load',session=session,url=origin+'/',html='<div id=p></div><div id=x></div>')
        call('evaluate',session=session,source='const x=document.getElementById("x"),p=document.getElementById("p");x.innerHTML="<script src=\'/probe.js\'></script>";const s=x.firstChild;p.prepend(s);p.replaceChildren(s,"Tail");s.replaceWith(s);p.append(s)')
        time.sleep(.15);check('inert-script-batch-moves-no-network',hits,[])
        call('load',session=session,url=origin+'/',html='<p>Policy</p>')
        result=call('evaluate',session=session,source='const meta=document.createElement("meta"),script=document.createElement("script");meta.setAttribute("http-equiv","content-security-policy");meta.setAttribute("content","script-src \'none\'");script.src="/probe.js";document.head.prepend(meta,script);String(typeof unexpectedMutationScript)')
        check('same-batch-CSP-blocks-script',result['page']['result'],'undefined');check('CSP-warning-visible',any('CSP present' in w for w in result['page']['warnings']));time.sleep(.15);check('same-batch-CSP-no-network',hits,[])
        call('session.close',session=session);proc.stdin.close();assert proc.wait(timeout=5)==0
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
        server.shutdown();server.server_close();thread.join()
    after=inputs();assert before==after
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'real broker/OS sandbox; native ref checks after seven idle batch mutations, fatal quota recovery and conservative inserted CSP/inert script IO; no security audit',**before,'inputs_unchanged':True,'network_probe_requests':hits,'results':rows}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n');print(f'{len(rows)} mutation/ref/quota/policy checks passed; no probe network request')


if __name__=='__main__':main()
