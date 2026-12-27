#!/usr/bin/env python3
"""Local correctness reference for eleven script/timer/fetch/fragment/mutation/namespace/entity/module tasks; no performance comparison.

Uses an installed Chrome with a fresh temporary profile and its normal sandbox.
Never accesses the user's profile or disables Chrome's sandbox.
"""
import datetime
import functools
import hashlib
from html.parser import HTMLParser
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import threading

ROOT=Path(__file__).resolve().parents[1]
CHROME=Path('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome')


def main():
    (ROOT/'target').mkdir(exist_ok=True)
    version=subprocess.check_output([str(CHROME),'--version'],text=True,timeout=5).strip()
    tasks=[task for task in json.loads((ROOT/'benchmarks/tasks.json').read_text()) if task['name'] in ['external-blocking-defer','timers-fixed-settle','async-document-load','dynamic-inline-ordered','fetch-json-dom','fragment-insertion','template-fragment-move','variadic-dom-mutations','svg-mathml-namespaces','html-character-references','module-graph-live-bindings','import-map-json-dom','css-cascade-dom','external-css-import-dom','font-shorthand-dom','image-intrinsic-geometry']]
    by_fixture={task['fixture']:task for task in tasks}
    class Handler(SimpleHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            task=by_fixture.get(self.path.lstrip('/'))
            if not task:return super().do_GET()
            source=(ROOT/'benchmarks/fixtures'/task['fixture']).read_text()
            extra='<script>window.addEventListener("load",()=>setTimeout(()=>{const output=document.createElement("pre");output.id="rook-oracle";output.textContent=('+task['expression']+');document.body.appendChild(output)},50))</script>'
            source=source.replace('</body>',extra+'</body>') if '</body>' in source else source+extra
            body=source.encode();self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    class Output(HTMLParser):
        def __init__(self):super().__init__();self.capture=False;self.parts=[]
        def handle_starttag(self,tag,attrs):
            if tag=='pre' and dict(attrs).get('id')=='rook-oracle':self.capture=True
        def handle_endtag(self,tag):
            if tag=='pre':self.capture=False
        def handle_data(self,data):
            if self.capture:self.parts.append(data)
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Handler,directory=str(ROOT/'benchmarks/fixtures')))
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'version':version,'scope':'sixteen owned correctness tasks only; virtual-time output reference, no latency/RAM/security superiority comparison','sandbox_disabled':False,'profile':'fresh temporary directory, deleted after each task','results':[]}
    try:
        for task in tasks:
            with tempfile.TemporaryDirectory(prefix='chrome-reference-',dir=ROOT/'target') as profile:
                command=[str(CHROME),'--headless','--no-first-run','--no-default-browser-check','--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--user-data-dir='+profile,'--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--virtual-time-budget=150','--dump-dom',f'http://127.0.0.1:{server.server_port}/'+task['fixture']]
                process=subprocess.Popen(command,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
                try:stdout,stderr=process.communicate(timeout=20)
                finally:
                    try:os.killpg(process.pid,signal.SIGKILL)
                    except ProcessLookupError:pass
                    process.wait()
                output=Output();output.feed(stdout.decode(errors='replace'))
                try:actual=json.loads(''.join(output.parts));correct=process.returncode==0 and actual==task['expected']
                except ValueError:actual=None;correct=False
                report['results'].append({'task':task['name'],'expected':task['expected'],'actual':actual,'correct':correct,'exit_code':process.returncode,'stderr_tail':stderr[-4000:].decode(errors='replace') if not correct else ''})
    finally:server.shutdown();server.server_close();thread.join()
    paths=[CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    report['code_sha256']={str(path):hashlib.file_digest(path.open('rb'),'sha256').hexdigest() for path in paths if path.is_file()}
    target=ROOT/'reports/latest/chrome-correctness.json';target.write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({'version':version,'results':report['results']},indent=2))
    if not all(row['correct'] for row in report['results']):raise SystemExit(1)


if __name__=='__main__':main()
