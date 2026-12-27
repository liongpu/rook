#!/usr/bin/env python3
"""Exercise trusted document history, broker replay policy and browser references."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import json
import sys
import time

sys.dont_write_bytecode = True

from check_session_open import MDN, ref, require, server
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]
DEFINING = 'https://developer.mozilla.org/en-US/docs/Web/API/IntersectionObserver'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--live', action='store_true')
    parser.add_argument('--references', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    sources = [Path(__file__), *(ROOT/'scripts'/name for name in (
        'check_session_open.py', 'mcp_client.py', 'benchmark_browsers.py',
        'reference_browser.py', 'chrome_pipe.py', 'firefox_bidi.py')),
        binary, binary.with_name('rook-worker'), *(ROOT/'crates/rook-cli/src'/name for name in (
            'agent.rs','navigation_history.rs','mcp.rs','worker.rs'))]

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in sources}

    before = pins()
    hits, denied, rows, references = [], [], [], []
    redirected = {}
    document = {
        '/a': ('A', '<input id="q"><a id="next" href="/redirect">Open B</a>'),
        '/b': ('B', '<form method="post" action="/receipt"><input name="q" value="Rook">'
                    '<button id="submit" type="submit">Send</button></form>'),
        '/c': ('C', '<p>Branch</p>'),
        '/d': ('D', '<p>Original destination</p>'),
        '/new': ('New', '<p>Redirect target</p>'),
        '/receipt-view': ('Receipt', '<p>Sent</p>'),
    }

    def check(name, actual, expected):
        require(actual == expected, (name, actual, expected))
        rows.append(dict(name=name, correct=True, actual=actual, expected=expected))

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def respond(self, title, body):
            response = f'<!doctype html><title>{title}</title><h1>{title}</h1>{body}'.encode()
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(response)))
            self.end_headers()
            self.wfile.write(response)

        def do_GET(self):
            hits.append(['GET', self.path, ''])
            location = redirected.get(self.path, '/b' if self.path == '/redirect' else None)
            if location:
                self.send_response(302)
                self.send_header('Location', location)
                self.send_header('Content-Length', '0')
                self.end_headers()
            elif self.path in document:
                self.respond(*document[self.path])
            elif self.path.startswith('/cap/'):
                self.respond('Capacity', '')
            else:
                self.send_error(404)

        def do_POST(self):
            length = int(self.headers['Content-Length'])
            require(length <= 4096 and self.path == '/receipt', (length, self.path))
            hits.append(['POST', self.path, self.rfile.read(length).decode()])
            self.send_response(303)
            self.send_header('Location', '/receipt-view')
            self.send_header('Content-Length', '0')
            self.end_headers()

    class DeniedHandler(Handler):
        def do_GET(self):
            denied.append(self.path)
            self.respond('Denied', '')

    def call(name, **params):
        return json.loads(client.tool('rook_'+name, params))

    def state(session):
        info = call('history', session=session)['history']
        return [info['length'], info['index'], info['available_deltas']]

    def rejection(tool, expected, **params):
        try:
            call(tool, **params)
        except McpToolError as error:
            require(expected in str(error), str(error))
            return True
        raise RuntimeError((tool, 'unexpected success'))

    with ExitStack() as stack:
        denied_origin = stack.enter_context(server(DeniedHandler))
        origin = stack.enter_context(server(Handler))
        client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin])
        stack.callback(client.close)
        tools = client.initialize()['tools']
        schema = next(item['inputSchema'] for item in tools if item['name'] == 'rook_history')
        check('MCP bounds', [schema['required'],schema['properties']['delta']['minimum'],
                            schema['properties']['delta']['maximum']], [['session'],-63,63])
        blank = call('session_create')['session']
        check('empty history', state(blank), [0, None, []])
        check('initial boundary fails before requests',
              rejection('history','outside the retained entries',session=blank,delta=-1) and not hits, True)
        call('session_close', session=blank)

        first = call('session_create',url=origin+'/a')
        session = first['session']
        check('initial URL registers one document', state(session), [1,0,[]])
        filled = call('fill', session=session, ref=ref(first,'q'), value='transient')
        link = ref(filled,'next')
        second = call('click', session=session, ref=link)
        check('native link and HTTP redirect share one committed visit',
              [second['page']['url'], state(session), [row[1] for row in hits]],
              [origin+'/b',[2,1,[-1]],['/a','/redirect','/b']])
        back = call('history',session=session,delta=-1)
        check('back re-fetches the saved GET address in a fresh document',
              [back['page']['url'], state(session), back['document']>second['document'], hits[-1][1],
               next(node['value'] for node in back['page']['snapshot']['nodes'] if node['attributes'].get('id')=='q')],
              [origin+'/a',[2,0,[1]],True,'/a',''])
        check('refs from a previous document expire',
              rejection('click','stale or foreign reference',session=session,ref=link), True)
        forward = call('history',session=session,delta=1,capture_snapshot=False)
        check('forward loads the final redirect URL directly and omits snapshot',
              [forward['page']['url'],'snapshot' in forward['page'],hits[-1][1],state(session)],
              [origin+'/b',False,'/b',[2,1,[-1]]])

        b = call('snapshot',session=session)
        receipt = call('click',session=session,ref=ref(b,'submit'))
        check('form POST with a redirect to GET creates an unreplayable marker',
              [receipt['page']['url'], state(session),hits[-2:]],
              [origin+'/receipt-view',[3,2,[-2,-1]],[['POST','/receipt','q=Rook'],['GET','/receipt-view','']]])
        b = call('history',session=session,delta=-1)
        request_count = len(hits)
        check('POST entry rejects traversal before network',
              rejection('history','cannot be reopened by GET',session=session,delta=1) and len(hits)==request_count,True)
        check('rejecting a POST replay preserves existing refs',
              call('focus',session=session,ref=ref(b,'submit'))['page']['ok'] and state(session)==[3,1,[-1]],True)
        alias = call('evaluate',session=session,source="history.pushState({n:1},'', '/alias'); location.pathname")
        check('same-document routing keeps the fetched address in the document trail',
              [alias['page']['result'],state(session)],['/alias',[3,1,[-1]]])
        call('history',session=session,delta=-1)
        canonical = call('history',session=session,delta=1)
        check('document traversal uses the fetched URL instead of the script route',canonical['page']['url'],origin+'/b')

        call('load',session=session,url=origin+'/metadata',html='<p>Injected</p>')
        check('injected HTML replaces the forward branch with an unreplayable marker',state(session),[3,2,[-2,-1]])
        call('history',session=session,delta=-2)
        count = len(hits)
        check('synthetic metadata cannot acquire HTTP grants on replay',
              rejection('history','cannot be reopened by GET',session=session,delta=2) and len(hits)==count,True)
        call('navigate',session=session,url=origin+'/c')
        check('new navigation after Back discards forward entries',state(session),[2,1,[-1]])
        check('old forward branch is unreachable',rejection('history','outside the retained entries',session=session,delta=1),True)

        other = call('session_create',url=origin+'/d')['session']
        call('navigate',session=other,url=origin+'/c')
        redirected['/d'] = '/new'
        changed = call('history',session=other,delta=-1)
        check('traversal commits a successful changed redirect into its slot',
              [changed['page']['url'],state(other),state(session)],[origin+'/new',[2,0,[1]],[2,1,[-1]]])
        call('history',session=other,delta=1)
        redirected['/new'] = denied_origin+'/blocked'
        check('cross-origin policy revalidated on replay and state cursor not moved',
              rejection('history','public navigation port is not allowed',session=other,delta=-1)
              and not denied and state(other)==[2,1,[-1]],True)
        check('failed checked navigation clears prior live document',
              rejection('snapshot','navigate or load',session=other),True)
        del redirected['/new']
        recovered = call('history',session=other,delta=-1)
        check('failed traversal can be retried at the same slot',recovered['page']['url'],origin+'/new')
        call('session_close',session=other)
        call('session_close',session=session)

        capped = call('session_create',url=origin+'/cap/0',capture_snapshot=False)['session']
        for index in range(1,66):
            call('navigate',session=capped,url=origin+'/cap/'+str(index),capture_snapshot=False)
        check('retention limit keeps the most recent 64 entries',state(capped),[64,63,list(range(-63,0))])
        check('zero and out-of-range deltas are rejected',all(rejection('history','must be nonzero',session=capped,delta=d)
              for d in (0,64,-64)),True)
        boundary = call('history',session=capped,delta=-63,capture_snapshot=False)
        check('oldest retained visit is still traversable',
              [boundary['page']['url'], boundary['history']['index']],[origin+'/cap/2',0])
        call('session_close',session=capped)

        if args.references:
            from reference_browser import ReferenceBrowser
            for engine in ('rook','chrome','firefox'):
                number = len(hits)
                browser = ReferenceBrowser(engine,binary,origin,capture_snapshot=False)
                try:
                    actual = []
                    for operation, path in [('navigate','/a'),('navigate','/b'),(-1,'/a'),(1,'/b'),(-1,'/a'),('navigate','/c')]:
                        url = origin+path
                        if operation == 'navigate':
                            browser.navigate(url)
                        elif engine == 'rook':
                            browser.rook_page_call('rook_history',delta=operation)
                        elif engine == 'firefox':
                            browser.client.call('browsingContext.traverseHistory',
                                                dict(context=browser.client.context,delta=operation))
                        else:
                            current = browser.client.call('Page.getNavigationHistory',session=browser.session)
                            entry = current['entries'][current['currentIndex']+operation]['id']
                            browser.client.call('Page.navigateToHistoryEntry',dict(entryId=entry),browser.session)
                        deadline = time.monotonic()+8
                        while True:
                            value = json.loads(browser.evaluate('JSON.stringify([location.href, document.readyState, document.querySelector("h1")?.textContent])'))
                            if value[0]==url and value[1]=='complete':
                                break
                            require(time.monotonic()<deadline, (engine, operation, value, url))
                            time.sleep(.005)
                        actual.append([path,value[2]])
                    expected = [['/a','A'],['/b','B'],['/a','A'],['/b','B'],['/a','A'],['/c','C']]
                    check(engine+' native document traversal output',actual,expected)
                finally:
                    closed = browser.close()
                    require(closed['clean_exit'] and closed.get('profile_removed',True),closed)
                references.append(dict(engine=engine,version=browser.metadata,outputs=actual,http_requests=hits[number:],cleanup=closed))

    public = None
    if args.live:
        with ExitStack() as stack:
            client = McpClient([binary,'mcp'])
            stack.callback(client.close)
            client.initialize()
            first = call('session_create',url=MDN,capture_snapshot=False)
            session = first['session']
            second = call('navigate',session=session,url=DEFINING,capture_snapshot=False)
            back = call('history',session=session,delta=-1,capture_snapshot=False)
            second_visit = call('history',session=session,delta=1,capture_snapshot=False)
            public = [result['page']['url'] for result in (first,second,back,second_visit)]
            check('public HTTPS back and forward',public,[MDN,DEFINING,MDN,DEFINING])
            headings = json.loads(call('extract',session=session,selector='h1')['page']['result'])
            check('new realm extracts the destination heading',headings,['IntersectionObserver'])
            call('session_close',session=session)

    require(pins()==before,'Document history inputs changed')
    report = dict(generated_utc=datetime.now(timezone.utc).isoformat(),input_sha256=before,inputs_unchanged=True,
                  results=rows,references=references,http_requests=hits,denied_requests=denied,public=public)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(rows)} document history checks passed')


if __name__ == '__main__':
    main()
