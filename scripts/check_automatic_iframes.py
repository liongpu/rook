#!/usr/bin/env python3
"""Owned HTTP and browser-reference checks for automatic isolated iframe loading."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
from threading import Barrier, BrokenBarrierError
import time

sys.dont_write_bytecode = True

from check_iframe_composition import pixel
from check_iframe_open import LIVE_CHILD, frame
from check_session_open import ref, require, server
from mcp_client import McpClient, McpToolError
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser

PARENT = '''<title>Automatic frames</title><style>
html,body{margin:0} #extent{height:4400px}
#target{display:block;position:absolute;left:12px;top:12px;width:140px;height:96px;border:0}
#lazy{display:block;position:absolute;top:4000px;width:110px;height:70px;border:0}
</style><div id="extent"></div><iframe id="target" src="/eager"></iframe>
<iframe id="inline" src="/unexpected" srcdoc="<h1>Inline body</h1>"></iframe>
<iframe id="lazy" loading="lazy" src="/lazy"></iframe>'''
SHARED = dict(eager='Eager child', inline='Inline body', lazy='Lazy child')


def fixtures(hits, context):
    parallel = Barrier(2)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def reply(self, body='', headers=(), status=200):
            payload = ('<!doctype html>' + body).encode() if body else b''
            self.send_response(status)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(payload)))
            self.send_header('Cache-Control', 'no-store')
            for name, value in headers:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(payload)

        def do_GET(self):
            hits.append(dict(path=self.path, cookie=self.headers.get('Cookie', '')))
            if self.path == '/parent':
                self.reply(PARENT, [('Set-Cookie', 'parent_only=seed; Path=/')])
            elif self.path == '/eager':
                self.reply('<title>Eager child</title><style>html{background-color:#2070e0}</style><h1>Eager child</h1>',
                           [('Set-Cookie', 'child_only=discarded; Path=/')])
            elif self.path == '/lazy':
                self.reply('<title>Lazy child</title><h1>Lazy child</h1>')
            elif self.path in ('/replacement', '/inserted'):
                label = self.path[1:].capitalize()
                self.reply(f'<title>{label}</title><h1>{label}</h1>')
            elif self.path == '/capacity':
                self.reply(''.join(frame(f'/capacity-{i}').replace('id="target"', f'id="cap{i}"')
                                   for i in range(1, 5)))
            elif self.path in ('/capacity-1', '/capacity-2', '/capacity-3', '/capacity-4'):
                self.reply('<h1>Capacity child</h1>')
            elif self.path == '/parallel':
                self.reply(frame('/first') + frame('/second').replace('id="target"', 'id="other"'))
            elif self.path in ('/first', '/second'):
                try:
                    parallel.wait(2)
                except BrokenBarrierError:
                    context['parallel'].append(False)
                else:
                    context['parallel'].append(True)
                self.reply('<h1>Parallel child</h1>')
            elif self.path == '/restrictions':
                self.reply(frame('/start') + frame('/deny').replace('id="target"', 'id="denied"'),
                           [('Content-Security-Policy', "frame-src 'self'")])
            elif self.path == '/start':
                self.reply(headers=[('Location', context['other'] + '/unexpected')], status=302)
            elif self.path == '/deny':
                self.reply('<script>location.href="/unexpected"</script>', [('X-Frame-Options', 'DENY')])
            elif self.path == '/public':
                self.reply(frame(LIVE_CHILD))
            elif self.path == '/empty':
                self.reply('<h1>Empty</h1>')
            else:
                self.reply(status=404)
    return server(Handler)


def run_reference(engine, binary, origin):
    browser = ReferenceBrowser(engine, binary, origin)
    try:
        browser.navigate(origin + '/parent')
        browser.evaluate('window.scrollTo(0,3900)')
        expression = '''JSON.stringify({
            eager:document.querySelector("#target").contentDocument?.querySelector("h1")?.textContent,
            inline:document.querySelector("#inline").contentDocument?.querySelector("h1")?.textContent,
            lazy:document.querySelector("#lazy").contentDocument?.querySelector("h1")?.textContent
        })'''
        deadline = time.monotonic() + 5
        actual = {}
        while time.monotonic() < deadline:
            actual = json.loads(browser.evaluate(expression))
            if actual == SHARED:
                break
            time.sleep(.02)
        require(actual == SHARED, (engine, actual, SHARED))
    finally:
        closed = browser.close()
        require(closed['clean_exit'], closed)
    return dict(output=actual, server=browser.metadata, cleanup=closed)


def run_rook(binary, origin, other, hits, context, checks, live):
    client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin, '--allow-loopback-origin', other])

    def tool(name, **params):
        return json.loads(client.tool('rook_' + name, params))

    def check(label, actual, expected=True):
        require(actual == expected, (label, actual, expected))
        checks.append(dict(name=label, correct=True, actual=actual, expected=expected))

    def rejected(fragment, name='snapshot', **params):
        try:
            tool(name, **params)
        except McpToolError as error:
            require(fragment in str(error), (fragment, str(error)))
            return True
        raise RuntimeError(f'{name} unexpectedly succeeded')

    def paths():
        return [row['path'] for row in hits]

    def loads(value):
        return {item['node']: item['session'] for item in value.get('iframe_loads', []) if 'session' in item}

    def node(page, element):
        return next(item['id'] for item in page['page']['snapshot']['nodes']
                    if item['attributes'].get('id') == element)

    def heading(session):
        result = tool('extract', session=session, selector='h1')
        return json.loads(result['page']['result'])[0]

    def close(session):
        tool('session_close', session=session)

    try:
        meta = client.initialize()
        schema = next(t['inputSchema']['properties'] for t in meta['tools'] if t['name'] == 'rook_session_create')
        check('automatic iframe loading is discoverable and on by default', schema['automatic_frames']['default'])
        parent = tool('session_create', url=origin+'/parent')
        owner = parent['session']

        def navigate(path):
            return tool('navigate', session=owner, url=origin + path)

        def attach(page, element='target', **params):
            return tool('open_frame', session=owner, ref=ref(page, element), **params)

        opened = loads(parent)
        check('two eager iframe sessions automatically load from HTTP and srcdoc',
              sorted(opened), sorted([node(parent,'target'),node(parent,'inline')]))
        child, inline = opened[node(parent,'target')], opened[node(parent,'inline')]
        check('initial eager, lazy and srcdoc resource counts', paths(), ['/parent','/eager'])
        check('default render includes an automatically loaded child',
              pixel(decode_png(capture_png(tool, owner)[1], reconstruct=True), 15, 15), [32,112,224,255])
        parent = tool('snapshot', session=owner)
        reused = attach(parent, capture_snapshot=False)
        check('explicit AI open reuses the live auto child without another GET',
              [reused['session'], paths().count('/eager'), 'snapshot' in reused['page']], [child,1,False])
        check('automatic iframe keeps the parent cookie out of requests',
              next(row['cookie'] for row in hits if row['path']=='/eager'), '')
        cookies = tool('evaluate', session=owner, source='document.cookie')['page']['result']
        check('auto child Set-Cookie stays out of parent', cookies, 'parent_only=seed')
        scrolled = tool('scroll', session=owner, x=0, y=3900)
        lazy = loads(scrolled)[node(scrolled,'lazy')]
        check('lazy iframe loads as it becomes visible', paths().count('/lazy'), 1)
        shared = dict(eager=heading(child), inline=heading(inline), lazy=heading(lazy))
        check('shared browser output uses real child documents', shared, SHARED)

        changed = tool('evaluate', session=owner, source='document.querySelector("#target").src="/replacement"')
        replacement = loads(changed)[node(changed,'target')]
        check('changing source loads a fresh child and revokes the prior handle',
              [heading(replacement), rejected('unknown session', session=child)], ['Replacement',True])
        tool('snapshot', session=owner)
        check('unchanged parent operations do not refetch iframe source', paths().count('/replacement'), 1)
        removed = tool('evaluate', session=owner, source='document.querySelector("#target").remove()')
        check('removing iframe retires its worker', [bool(loads(removed)),rejected('unknown session',session=replacement)],
              [False,True])
        changed = tool('evaluate', session=owner, source='''const frame=document.createElement("iframe");
            frame.id="new-frame"; frame.src="/inserted"; document.body.append(frame)''')
        check('inserting a dynamic iframe loads native child document',
              heading(loads(changed)[node(changed,'new-frame')]), 'Inserted')

        capped = navigate('/capacity')
        slots = loads(capped)
        check('automatic iframe sessions respect the four-session broker cap', len(slots), 3)
        claimed = attach(capped,'cap1')['session']
        spare = tool('session_create')['session']
        check('an explicit session can reclaim an unclaimed automatic worker',
              [heading(claimed), rejected('unknown session',session=slots[node(capped,'cap3')])], ['Capacity child',True])
        close(spare)
        recovered = tool('snapshot',session=owner)
        check('deferred frame starts when a slot becomes free',
              heading(loads(recovered)[node(recovered,'cap4')]), 'Capacity child')

        parallel = navigate('/parallel')
        check('independent eager iframe HTTP requests overlap',
              [len(loads(parallel)),sorted(context['parallel'])], [2,[True,True]])
        restricted = navigate('/restrictions')
        check('parent navigation retires automatic child workers',
              all(rejected('unknown session',session=session) for session in loads(parallel).values()))
        errors = [item['error'] for item in restricted['iframe_loads'] if 'error' in item]
        check('CSP and X-Frame-Options failures do not fail the parent',
              [restricted['page']['ok'], len(errors), any('parent CSP' in e for e in errors),
               any('X-Frame-Options' in e for e in errors)], [True,2,True,True])
        tool('snapshot',session=owner)
        check('denied redirect and script never reached destination', paths().count('/unexpected'), 0)
        check('denied sources do not retry after read-only parent commands',
              [paths().count('/start'), paths().count('/deny')], [1,1])

        manual = tool('session_create',url=origin+'/parent',automatic_frames=False)
        check('manual mode keeps explicit attachment behavior', len(loads(manual)),0)
        close(manual['session'])
        current = navigate('/empty')
        check('empty document produces no iframe load records', len(loads(current)),0)
        injected = tool('load', session=owner, url=origin+'/parent',
                        html=frame(other+'/unexpected'))
        check('trusted markup URL metadata does not grant automatic network frame authority',
              any('requires a fetched parent' in item.get('error','') for item in injected['iframe_loads']))
        check('trusted stored markup did not issue a remote frame request', paths().count('/unexpected'),0)
        minimal = tool('session_create', url=origin+'/parent', capture_snapshot=False)
        check('frame discovery is independent of optional parent snapshots',
              [len(loads(minimal)), 'snapshot' in minimal['page']], [2, False])
        close(minimal['session'])

        live_result = None
        if live:
            public = navigate('/public')
            live_session = loads(public)[node(public,'target')]
            snapshot = tool('snapshot',session=live_session)
            check('public HTTPS iframe loads without explicit AI attachment',
                  [snapshot['page']['url'], snapshot['page']['snapshot']['title']], [LIVE_CHILD,'Example Domain'])
            live_result = snapshot['page']['url']
        close(owner)
        return dict(output=shared,live=live_result)
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--references',action='store_true')
    parser.add_argument('--live',action='store_true')
    args=parser.parse_args()
    binary=args.rook.resolve()
    paths_to_pin=(Path(__file__),binary,binary.with_name('rook-worker'))

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest() for path in paths_to_pin}

    before=pins()
    hits,checks,references=[],[],{}
    context={'parallel':[]}
    report=dict(input_sha256=before,checks=checks,requests=hits,references=references,
                generated_utc=datetime.now(timezone.utc).isoformat())
    try:
        with ExitStack() as stack:
            origin=stack.enter_context(fixtures(hits,context))
            other=context['other']=stack.enter_context(fixtures(hits,context))
            report['rook']=run_rook(binary,origin,other,hits,context,checks,args.live)
        if args.references:
            for engine in ('chrome','firefox'):
                with fixtures([],{'parallel': []}) as origin:
                    references[engine]=run_reference(engine,binary,origin)
        report['inputs_unchanged']=before==pins()
        require(report['inputs_unchanged'],'Automatic iframe inputs drifted')
    except Exception as error:
        report['fatal_error']=repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(checks)} automatic iframe checks passed')


if __name__=='__main__':
    main()
