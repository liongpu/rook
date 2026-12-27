#!/usr/bin/env python3
"""Owned end-to-end session/ref/navigation/cleanup checks, with real sandbox IPC."""
import json
from pathlib import Path
import select
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT=Path(__file__).resolve().parents[1]


def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/rook').resolve()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            if self.path=='/next':body=b'<title>Next</title><p id=done>Arrived</p><script>globalThis.secret=42</script>'
            elif self.path=='/loop':body=b'<script>location.href="/loop"</script>'
            elif self.path=='/private':body=b'<script>location.href="http://169.254.169.254/latest/meta-data/"</script>'
            else:body=b'<title>First</title><a id=link href="/next">Next</a>'
            self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    origin=f'http://127.0.0.1:{server.server_port}'
    process=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    count=0
    def call(method,params=None,ok=True):
        nonlocal count
        count+=1
        process.stdin.write((json.dumps({'id':count,'method':method,'params':params or {}})+'\n').encode());process.stdin.flush()
        assert select.select([process.stdout],[],[],15)[0],('agent timed out',method)
        line=process.stdout.readline();assert line,('agent closed',method)
        response=json.loads(line)
        assert response['id']==count and response['ok'] is ok,(method,response)
        return response.get('result',response)
    def ref(result,name):
        return next(node['ref'] for node in result['page']['snapshot']['nodes'] if node['attributes'].get('id')==name)
    def page(method,session,**kwargs):return call(method,{'session':session,**kwargs})
    try:
        a=call('session.create')['session'];b=call('session.create')['session']
        call('snapshot',{'session':a},ok=False)
        html='''<title>Workflow</title><input id=name><button id=go onclick="document.getElementById('out').textContent='Hello '+document.getElementById('name').value">Go</button><p id=out>Waiting</p><script>globalThis.secret=123;document.querySelector=()=>{throw new Error('spoofed query')};</script>'''
        first=page('load',a,html=html,url=origin+'/')
        input_ref=ref(first,'name');old_go=ref(first,'go')
        other=page('load',b,html='<p id=out>Separate</p>',url=origin+'/')
        call('click',{'session':b,'ref':old_go},ok=False)
        assert page('evaluate',b,source='typeof secret')['page']['result']=='undefined'
        filled=page('fill',a,ref=input_ref,value='Phúc')
        call('click',{'session':a,'ref':old_go},ok=False)
        clicked=page('click',a,ref=ref(filled,'go'))
        assert 'Hello Phúc' in clicked['page']['snapshot']['text']
        extracted=page('extract',a,selector='#out');assert json.loads(extracted['page']['result'])==['Hello Phúc']
        assert page('wait',a,selector='#out',timeout_ms=0)['condition_met']
        assert not page('wait',a,selector='#absent',timeout_ms=20)['condition_met']
        before=page('snapshot',a);stale=ref(before,'go')
        page('evaluate',a,source="document.getElementById('go').remove(); document.body.appendChild(document.createElement('button'))")
        call('click',{'session':a,'ref':stale},ok=False)
        call('fill',{'session':a,'ref':ref(filled,'name'),'value':'stale'},ok=False)
        linked=page('navigate',a,url=origin+'/')
        navigated=page('click',a,ref=ref(linked,'link'))
        assert navigated['page']['snapshot']['title']=='Next' and navigated['page']['url']==origin+'/next' and navigated['navigations']==[origin+'/next']
        result_only = page('evaluate', a, source='secret', capture_snapshot=False)['page']
        assert result_only['result'] == '42' and 'snapshot' not in result_only
        call('evaluate', {'session': a, 'source': 'secret', 'capture_snapshot': None}, ok=False)
        page('load',a,html='<p id=safe>fresh</p>',url=origin+'/')
        assert page('evaluate',a,source='typeof secret')['page']['result']=='undefined'
        call('navigate',{'session':a,'url':origin+'/private'},ok=False)
        call('snapshot',{'session':a},ok=False)
        call('navigate',{'session':a,'url':origin+'/loop'},ok=False)
        call('snapshot',{'session':a},ok=False)
        page('load',a,html='<p>healthy</p>')
        call('evaluate',{'session':a,'source':'while(true){}'},ok=False)
        call('snapshot',{'session':a},ok=False)
        page('load',a,html='<p>recovered</p>')
        assert page('snapshot',a)['page']['snapshot']['text']=='recovered'
        call('evaluate',{'session':a,'source':'1','extra':'reject'},ok=False)
        c=call('session.create')['session'];d=call('session.create')['session'];call('session.create',ok=False)
        call('session.close',{'session':c});call('snapshot',{'session':c},ok=False)
        call('session.close',{'session':d});call('session.close',{'session':b})
        # Own process-tree PIDs, then require EOF to reap the remaining worker.
        import psutil
        children=psutil.Process(process.pid).children(recursive=True)
        assert children,'expected a persistent sandbox worker'
        process.stdin.close();assert process.wait(timeout=5)==0,process.stderr.read().decode()
        assert all(not child.is_running() for child in children),'worker leaked after EOF'
        count+=1
    finally:
        if process.poll() is None:process.kill();process.wait()
        server.shutdown();server.server_close();thread.join()
    # Frame limits fail closed without accumulating an unbounded line.
    for payload in [b'x'*(512*1024+1),b'{"id":1}']:
        result=subprocess.run([str(binary),'agent'],input=payload,capture_output=True,timeout=5)
        assert result.returncode!=0 and (b'frame' in result.stderr),result
        count+=1
    for invalid in [[],None,1,True,'']:
        payload=(json.dumps({'id':1,'method':'session.create','params':invalid})+'\n').encode()
        result=subprocess.run([str(binary),'agent'],input=payload,capture_output=True,timeout=5)
        reply=json.loads(result.stdout);assert result.returncode==0 and not reply['ok'] and 'invalid parameters: expected object' in reply['error'],reply
        count+=1
    print(f'{count} agent session/ref/navigation/resource-cleanup checks passed.')


if __name__=='__main__':main()
