#!/usr/bin/env python3
"""Observe iframe message delivery through owned HTTP while broker stdin is idle."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import subprocess
import sys
from threading import Event
import time

sys.dont_write_bytecode = True

from benchmark_browsers import descendants
from check_session_open import require, server
from mcp_client import MAX_FRAME, McpClient
from reference_browser import ReferenceBrowser


PARENT = """<!doctype html><p id="state">Waiting</p>
<script>
let received=0;
addEventListener('message',event=>{
    if(event.origin!==CHILD_ORIGIN||event.source!==document.querySelector('#target').contentWindow)return;
    let message=event.data;
    if(message==='replace'){
        document.querySelector('#target').src=CHILD_ORIGIN+'/new-child';
        return;
    }
    if(typeof message==='string'&&message.startsWith('burst:')){
        if(message!=='burst:'+received++)fetch('/stale');
        if(received!==24)return;
        message='burst';
    }
    document.querySelector('#state').textContent=message;
    event.source.postMessage('ack:'+message,event.origin);
});
</script>"""

CHILD = """<!doctype html><script>
addEventListener('message',event=>{
    if(event.origin===ROOT_ORIGIN&&event.source===parent&&event.data==='ack:'+LABEL)
        fetch(PROOF);
});
fetch('/release').then(response=>{
    if(!response.ok)return;
    if(LABEL==='replace')setTimeout(()=>fetch('/stale'),500);
    setTimeout(()=>{
        if(LABEL==='burst'){
            for(let i=0;i<24;i++)parent.postMessage('burst:'+i,ROOT_ORIGIN);
        }else{
            parent.postMessage(LABEL,ROOT_ORIGIN);
        }
    },10);
});
</script>"""


def fixture(requests, pages, proof, release):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append(self.path)
            if self.path == '/proof':
                proof.set()
            body = pages.get(self.path, '').encode()
            if self.path == '/release':
                status = 200 if release.wait(2) else 503
            else:
                status = 200 if self.path in pages or self.path in ('/proof', '/stale') else 404
            self.send_response(status)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    return server(Handler)


def scenarios(root, child, mode):
    changing = mode == 'replace'
    path = '/old-child' if changing else '/child'
    shell = PARENT.replace('CHILD_ORIGIN', json.dumps(child))
    shell += f'<iframe id="target" src="{child}{path}"></iframe>'

    def page(label):
        return (CHILD.replace('ROOT_ORIGIN', json.dumps(root)).replace('LABEL', json.dumps(label))
                .replace('PROOF', json.dumps('/proof')))

    if changing:
        return shell, {path:page('replace'), '/new-child':page('replacement')}, 'replacement'
    label = 'burst' if mode=='burst' else 'child'
    return shell, {path:page(label)}, label


def read_reply(client, protocol, sequence):
    packet = client.responses.get(timeout=5)
    if isinstance(packet, Exception):
        raise packet
    reply, _wire = packet
    require(reply['id'] == sequence, (protocol, 'unexpected stdout frame', reply))
    if protocol == 'mcp':
        require(not reply['result']['isError'], reply)
        return json.loads(reply['result']['content'][0]['text'])
    require(reply['ok'], reply)
    return reply['result']


def make_call(protocol, sequence, method, params):
    if protocol == 'mcp':
        return {'jsonrpc':'2.0', 'id':sequence, 'method':'tools/call',
                'params':{'name':'rook_'+method.replace('.', '_'), 'arguments':params}}
    return {'id':sequence, 'method':method, 'params':params}


def rook_case(binary, protocol, mode):
    proof, release, root_pages, child_pages = Event(), Event(), {}, {}
    requests = []
    with fixture(requests, root_pages, proof, release) as root, fixture(requests, child_pages, proof, release) as child:
        shell, documents, expected = scenarios(root, child, mode)
        root_pages['/parent'] = shell
        child_pages.update(documents)
        client = McpClient([str(binary), protocol, '--allow-loopback-origin', root,
                            '--allow-loopback-origin', child])
        try:
            if protocol == 'mcp':
                client.initialize()
            client.seq += 1
            client.send(make_call(protocol, client.seq, 'session.create', {'url':root+'/parent'}))
            page = read_reply(client, protocol, client.seq)
            first_worker, = page['iframe_loads']
            client.seq += 1
            code = "document.querySelector('#state').textContent"
            params = {'session':page['session'], 'source':code, 'capture_snapshot':False}
            pending = make_call(protocol, client.seq, 'evaluate', params)
            line = json.dumps(pending).encode()+b'\n'
            split = len(line)//2
            if mode == 'partial':
                client.proc.stdin.write(line[:split])
                client.proc.stdin.flush()
            start = time.monotonic()
            release.set()
            idle_delivered = proof.wait(.8)
            interim_ms = (time.monotonic()-start)*1000
            interim_stdout_empty = client.responses.empty()
            if mode == 'partial':
                client.proc.stdin.write(line[split:])
                client.proc.stdin.flush()
            else:
                client.send(pending)
            verified = read_reply(client, protocol, client.seq)['page']['result']
            if mode == 'replace' and idle_delivered:
                # Give the former document's owned timer an opportunity to run.
                time.sleep(.55)
            return dict(idle_delivered=idle_delivered, reply_during_idle=not interim_stdout_empty,
                        expected=expected, visible=verified, wait_ms=interim_ms, paths=requests,
                        first_session=first_worker['session'])
        finally:
            client.close()


def reference_case(engine, binary):
    proof, release, root_pages, child_pages = Event(), Event(), {}, {}
    requests = []
    with fixture(requests, root_pages, proof, release) as root, fixture(requests, child_pages, proof, release) as child:
        shell, documents, expected = scenarios(root, child, 'idle')
        root_pages['/parent'] = shell
        child_pages.update(documents)
        browser = ReferenceBrowser(engine, binary, root, (child,))
        try:
            browser.navigate(root+'/parent')
            release.set()
            idle_delivered = proof.wait(2)
            visible = browser.evaluate("document.querySelector('#state').textContent")
            require(idle_delivered and visible == expected, (engine, idle_delivered, visible))
        finally:
            cleanup = browser.close()
        require(cleanup['clean_exit'], (engine, cleanup))
        return dict(idle_delivered=idle_delivered, visible=visible, cleanup=cleanup,
                paths=requests, server=browser.metadata)


def validate_framing(binary):
    fragments = [(b'{"jsonrpc":', 'unterminated JSON frame'),
                 (b'x'*(MAX_FRAME+1), 'JSON frame size limit exceeded')]
    results = {}
    for protocol in ('mcp', 'agent'):
        for data, expected in fragments:
            process = subprocess.run([str(binary), protocol], input=data, capture_output=True, timeout=5)
            results[f'{protocol}: {expected}'] = (
                process.returncode != 0 and not process.stdout and expected.encode() in process.stderr
            )
        client = McpClient([str(binary),protocol])
        try:
            if protocol=='mcp':
                client.initialize()
            client.seq += 1
            client.send(make_call(protocol,client.seq,'session.create',{}))
            owner = read_reply(client,protocol,client.seq)
            # Session creation reserves capacity. The first load starts the
            # worker whose cleanup this framing check must actually observe.
            require('session' in owner and not descendants(client.proc.pid),
                    (protocol,'empty session unexpectedly created a worker'))
            client.seq += 1
            client.send(make_call(protocol,client.seq,'load',{
                'session':owner['session'], 'html':'<title>Framing</title>'}))
            loaded = read_reply(client,protocol,client.seq)
            require(loaded.get('session') == owner['session'] and loaded['page']['ok'],
                    (protocol,'first document did not load in its owning session'))
            workers = descendants(client.proc.pid)
            require(len(workers)==1 and Path(workers[0].exe()) == binary.with_name('rook-worker'),
                    (protocol,'owned worker was not observed'))
            client.proc.stdin.write(b'{"id":')
            client.proc.stdin.close()
            status = client.proc.wait(timeout=5)
            results[f'{protocol}: malformed framing reaps the open session before exit'] = (
                status!=0 and all(not worker.is_running() for worker in workers)
            )
        finally:
            client.close(strict=False)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--baseline', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    root = Path(__file__).resolve()

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest()
                for path in (root,binary,binary.with_name('rook-worker'))}

    before = pins()
    cases, checks, references = {}, [], {}
    report = dict(input_sha256=before, checks=checks, cases=cases, references=references,
                  generated_utc=datetime.now(timezone.utc).isoformat())

    def check(name, actual, expected):
        checks.append(dict(name=name,actual=actual,expected=expected,correct=actual==expected))
        require(actual==expected, (name,actual,expected))

    try:
        for protocol in ('mcp','agent'):
            for mode in ('idle','partial') if args.baseline else ('idle','partial','replace','burst'):
                key = f'{protocol}/{mode}'
                result = cases[key] = rook_case(binary, protocol, mode)
                check(key+' completes the HTTP acknowledgement without another client command',
                      result['idle_delivered'], not args.baseline)
                check(key+' keeps unsolicited stdout empty', result['reply_during_idle'], False)
                if not args.baseline:
                    check(key+' returns the transitioned DOM on the next request',
                          result['visible'], result['expected'])
                    if mode == 'replace':
                        check(key+' revokes the old child and attaches the replacement while idle',
                              [result['paths'].count('/new-child'), result['paths'].count('/stale')], [1,0])
                    if mode == 'burst':
                        check(key+' preserves message order across idle batches',
                              result['paths'].count('/stale'), 0)
        if not args.baseline:
            for name,correct in validate_framing(binary).items():
                check(name,correct,True)
        if args.references:
            for engine in ('chrome','firefox'):
                references[engine] = reference_case(engine,binary)
        report['inputs_unchanged'] = pins()==before
        require(report['inputs_unchanged'], 'Idle message check inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(checks)} idle iframe messaging checks passed')


if __name__ == '__main__':
    main()
