#!/usr/bin/env python3
"""Shared large-DOM output fixture and optional public MCP navigation."""
import argparse
from datetime import datetime, timezone
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
import threading
from urllib.parse import urljoin

sys.dont_write_bytecode = True
from check_dom_capacity import CAPACITY_MANIFEST, body
from mcp_client import McpClient, McpToolError
from reference_browser import ReferenceBrowser
from reference_inputs import inputs as reference_inputs

ROOT = Path(__file__).resolve().parents[1]
FIXTURE_NODES = 12 * 1024
SOURCE = '''JSON.stringify((()=>{const tail=document.querySelector('#tail');
tail.value='Checked';tail.dataset.capacity='large';
return [document.body.children.length,document.querySelectorAll('i').length,
tail.value,tail.dataset.capacity];})())'''
EXPECTED = [FIXTURE_NODES-5, FIXTURE_NODES-6, 'Checked', 'large']
PAGES = {
    'https://en.wikipedia.org/wiki/HTML': 'HTML - Wikipedia',
    'https://en.wikipedia.org/wiki/Go_(programming_language)':'Go (programming language) - Wikipedia',
}
ABOUT = '/wiki/Wikipedia:About'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def owned_fixture(binary, baseline, obscura):
    limit = json.loads(CAPACITY_MANIFEST.read_text())['node_limit']
    payload = body(FIXTURE_NODES, limit)
    hits = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            if self.path != '/wide':
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header('Content-Type', 'text/html;charset=utf-8')
            self.send_header('Content-Length', str(len(payload)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(payload)
            hits.append(self.path)

    server = ThreadingHTTPServer(('127.0.0.1',0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    origin = f'http://127.0.0.1:{server.server_port}'
    url = origin+'/wide'
    rows = []
    try:
        for engine in ('rook','chrome','firefox'):
            browser = ReferenceBrowser(engine, binary, origin)
            try:
                browser.navigate(url)
                actual = json.loads(browser.evaluate(SOURCE))
                assert actual == EXPECTED, (engine, actual)
            finally:
                cleanup = browser.close()
            assert cleanup['clean_exit'] and cleanup.get('profile_removed',True), cleanup
            rows.append(dict(engine=engine, actual=actual, viewport=browser.viewport, cleanup=cleanup))
        if obscura:
            result = subprocess.run([str(obscura),'fetch',url,'--allow-private-network','--wait','0',
                                     '--eval',SOURCE,'--quiet'],capture_output=True,text=True,timeout=15,check=True)
            actual = json.loads(result.stdout)
            assert actual == EXPECTED, ('obscura', actual)
            rows.append(dict(engine='obscura', actual=actual, exit_code=result.returncode))
        if baseline:
            old = subprocess.run([str(baseline),'open',url,'--allow-loopback-origin',origin,
                                  '--eval',SOURCE,'--result-only','--json'],
                                 capture_output=True,text=True,timeout=15)
            failed = json.loads(old.stdout)
            assert old.returncode!=0 and not failed['ok'] and 'DOM node limit exceeded' in failed['error']
            rows.append(dict(engine='previous_rook', rejected=failed['error'], exit_code=old.returncode))
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
    assert len(hits)==len(rows), hits
    return dict(nodes=FIXTURE_NODES, sha256=hashlib.sha256(payload).hexdigest(), bytes=len(payload),
                exact_HTTP_transfers=len(hits), expected=EXPECTED, results=rows)


def public_pages(binary, *, baseline):
    client = McpClient([str(binary),'mcp'])
    results = []

    def tool(name, **args):
        return json.loads(client.tool('rook_'+name, args))

    try:
        client.initialize()
        for url,title in PAGES.items():
            session = tool('session_create')['session']
            try:
                try:
                    page = tool('navigate', session=session, url=url)['page']
                except McpToolError as error:
                    assert baseline and 'DOM node limit exceeded' in str(error), error
                    results.append(dict(url=url,rejected='DOM node limit exceeded'))
                    continue
                assert not baseline
                assert page['http_status']==200 and page['realm_valid'] and page['document_complete']
                assert page['snapshot']['title']==title
                snap = page['snapshot']
                prefix_hash = hashlib.sha256(snap['text'].encode()).hexdigest()
                seen = set()
                pages = 0
                while True:
                    nodes = snap['nodes']
                    ids = {node['id'] for node in nodes}
                    assert len(ids) == len(nodes) and not (seen & ids)
                    seen.update(ids)
                    pages += 1
                    if not snap.get('next_cursor'):
                        break
                    snap = tool('snapshot',session=session,cursor=snap['next_cursor'])['page']['snapshot']
                last = max(seen)
                assert last >= 8192 and pages > 1
                output = dict(url=page['url'],http_status=page['http_status'],title=title,highest_ref_node=last,
                              semantic_nodes=len(seen),snapshot_pages=pages,summary_sha256=prefix_hash,
                              warnings=page.get('warnings',[]))
                if url.endswith('/HTML'):
                    node = next(n for n in snap['nodes'] if n['attributes'].get('href')==ABOUT)
                    assert node['id'] >= 8192
                    clicked = tool('click',session=session,ref=node['ref'])['page']
                    assert clicked['url']==urljoin(url,ABOUT) and clicked['http_status']==200
                    assert clicked['document_complete'] and clicked['realm_valid']
                    output['clicked'] = dict(url=clicked['url'],http_status=clicked['http_status'],ref_node=node['id'])
                results.append(output)
            finally:
                tool('session_close',session=session)
    finally:
        client.close()
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--baseline',type=Path)
    parser.add_argument('--obscura',type=Path)
    parser.add_argument('--live',action='store_true')
    parser.add_argument('--output',required=True,type=Path)
    args = parser.parse_args()
    binary = args.rook.resolve()
    baseline = args.baseline.resolve() if args.baseline else None
    obscura = args.obscura.resolve() if args.obscura else None
    pinned = [CAPACITY_MANIFEST]
    if obscura:
        assert digest(obscura)=='f38b86b84c97e679f20ef814eeb26198bfbd6451fe7a7fcadf4c3049395b012f'
        pinned.append(obscura)
    if baseline:
        pinned.extend([baseline,baseline.with_name('rook-worker')])

    def pins():
        return dict(reference=reference_inputs(binary),extra={str(path):digest(path) for path in pinned})

    before = pins()
    owned = owned_fixture(binary,baseline,obscura)
    live = public_pages(binary,baseline=False) if args.live else []
    old = public_pages(baseline,baseline=True) if args.live and baseline else []
    assert before == pins()
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(),input_pins=before,
                  inputs_unchanged=True,clean_exit=True,fixture=owned,live=live,baseline_live=old,
                  scope='Owned equal JavaScript output on one 12,288-node fixture and optional public GET-only MCP evidence.')
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    print('Large DOM shared fixture and optional public navigation passed')


if __name__=='__main__':main()
