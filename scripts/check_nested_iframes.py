#!/usr/bin/env python3
"""Verify isolated nested iframe sessions, ancestor policy and painted point input."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True

from check_iframe_composition import pixel
from check_iframe_open import LIVE_CHILD
from check_point_activation import click as reference_click
from check_session_open import ref, require, server
from check_svg_paint import capture as reference_capture
from mcp_client import McpClient, McpToolError
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser

BASE = '<style>html,body{margin:0}iframe{display:block;border:0}</style>'
BLUE = [32, 112, 224, 255]
ORANGE = [224, 160, 32, 255]
POINT = (45, 49)
SHARED = dict(heading='Nested leaf', before=BLUE, after=ORANGE, clicked='yes')


def frame(source, element='target', left=0, top=0, width=180, height=120, attributes=''):
    return (f'<iframe id="{element}" src="{source}" {attributes} style="position:absolute;'
            f'left:{left}px;top:{top}px;width:{width}px;height:{height}px"></iframe>')


def leaf():
    return '''<title>Leaf title</title><h1 style="display:none">Nested leaf</h1><style>
      #hit{position:absolute;left:8px;top:8px;width:54px;height:26px;border:0;padding:0;background-color:#2070e0}
      #hit[data-hit]{background-color:#e0a020}form{margin-top:42px}</style>
      <button id="hit" aria-label="Hit leaf" onclick="this.setAttribute('data-hit','yes')"></button>
      <form action="/forbidden"><button id="submit">Submit</button></form>
      <script>globalThis.leafScriptRan = true</script>'''


def fixtures(hits, endpoint, delay=0):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            hits.append(dict(path=self.path, port=self.server.server_port,
                             cookie=self.headers.get('Cookie', '')))
            if delay:
                time.sleep(delay / 1000)
            headers = []
            if self.path == '/top':
                body = frame('/middle', 'outer', 20, 24)
                headers = [('Set-Cookie', 'root_private=seed; Path=/')]
            elif self.path == '/middle':
                body = frame('/leaf', 'inner', 12, 14, 100, 62)
                headers = [('Set-Cookie', 'middle_private=discard; Path=/')]
            elif self.path == '/leaf':
                body = leaf()
                headers = [('Set-Cookie', 'leaf_private=discard; Path=/')]
            elif self.path == '/bench-top':
                body = frame('/bench-middle', 'outer', 20, 24)
            elif self.path == '/bench-middle':
                body = frame('/bench-leaf', 'inner', 12, 14, 100, 62)
            elif self.path == '/bench-leaf':
                body = leaf()
            elif self.path == '/resized':
                body = '''<iframe id="inner" src="/leaf" style="width:50vw;height:80px"></iframe>'''
            elif self.path == '/lazy':
                body = '<div style="height:600px"></div>' + frame('/leaf', 'inner', top=490, attributes='loading="lazy"')
            elif self.path == '/resize-root':
                body = frame('/resized', 'outer')
            elif self.path == '/lazy-root':
                body = frame('/lazy')
            elif self.path == '/depth-root':
                body = frame('/depth-one')
            elif self.path == '/depth-one':
                body = frame('/depth-two')
            elif self.path == '/depth-two':
                body = frame('/depth-three')
            elif self.path == '/depth-three':
                body = frame('/forbidden')
            elif self.path == '/repeat':
                body = frame('/repeat#again')
            elif self.path == '/sandbox':
                body = frame('/middle', attributes='sandbox')
            elif self.path == '/opaque':
                body = frame('/xfo-middle', attributes='sandbox')
            elif self.path == '/cross':
                remote = endpoint['remote']
                body = frame(remote + '/csp-middle', 'csp') + frame(remote + '/xfo-middle', 'xfo', top=135)
            elif self.path == '/cross-navigation':
                body = frame(endpoint['remote'] + '/middle')
            elif self.path == '/csp-middle':
                body = frame('/csp-leaf')
            elif self.path == '/xfo-middle':
                body = frame('/xfo-leaf')
            elif self.path == '/csp-leaf':
                body = '<h1>CSP leaf</h1>'
                headers = [('Content-Security-Policy', "frame-ancestors 'self'")]
            elif self.path == '/xfo-leaf':
                body = '<h1>XFO leaf</h1>'
                headers = [('X-Frame-Options', 'SAMEORIGIN')]
            elif self.path == '/public-root':
                body = frame('/public-middle')
            elif self.path == '/public-middle':
                body = frame(LIVE_CHILD)
            else:
                body = '<h1>Replacement</h1>'
            payload = ('<!doctype html>' + BASE + body).encode()
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(payload)))
            self.send_header('Cache-Control', 'no-store')
            for name, value in headers:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(payload)

    return server(Handler)


def run_reference(engine, binary, origin):
    browser = ReferenceBrowser(engine, binary, origin)
    try:
        browser.navigate(origin + '/top')
        raw, _ = reference_capture(browser, width=320, height=180)
        before = pixel(decode_png(raw, allow_rgb=True, reconstruct=True), *POINT)
        reference_click(browser, *POINT)
        heading, clicked = json.loads(browser.evaluate('''JSON.stringify([
            document.querySelector('#outer').contentDocument.querySelector('#inner')
                .contentDocument.querySelector('h1').textContent,
            document.querySelector('#outer').contentDocument.querySelector('#inner')
                .contentDocument.querySelector('#hit').getAttribute('data-hit')])'''))
        raw, _ = reference_capture(browser, width=320, height=180)
        after = pixel(decode_png(raw, allow_rgb=True, reconstruct=True), *POINT)
        output = dict(heading=heading, clicked=clicked, before=before, after=after)
        require(output == SHARED, (engine, output, SHARED))
    finally:
        cleanup = browser.close()
        require(cleanup['clean_exit'], cleanup)
    return dict(output=output, cleanup=cleanup, server=browser.metadata)


def run_rook(binary, origin, remote, hits, checks, live):
    client = McpClient([binary, 'mcp', '--allow-loopback-origin', origin,
                        '--allow-loopback-origin', remote])

    def tool(method, **params):
        return json.loads(client.tool('rook_' + method, params))

    def check(name, actual, expected=True):
        require(actual == expected, (name, actual, expected))
        checks.append(dict(name=name, actual=actual, expected=expected, correct=True))

    def reject(method, fragment, **params):
        try:
            tool(method, **params)
        except McpToolError as error:
            require(fragment in str(error), (method, fragment, str(error)))
            return True
        raise RuntimeError(f'{method} unexpectedly succeeded')

    def open_frame(session, element):
        current = tool('snapshot', session=session)
        return tool('open_frame', session=session, ref=ref(current, element))

    def parent(path, **options):
        return tool('session_create', url=origin + path, **options)

    def nested(value):
        first, = value['iframe_loads']
        second, = first['iframe_loads']
        return first['session'], second['session']

    def value(session, source):
        return tool('evaluate', session=session, source=source)['page']['result']

    def close(session):
        tool('session_close', session=session)

    def capture_point(session):
        meta, raw = capture_png(tool, session)
        return meta, pixel(decode_png(raw, meta, reconstruct=True), *POINT)

    def paths():
        return [row['path'] for row in hits]

    try:
        client.initialize()
        top = parent('/top')
        root = top['session']
        middle, child = nested(top)
        check('root, middle and nested leaf loaded over HTTP exactly once', paths(), ['/top', '/middle', '/leaf'])
        check('cookies remain root-only across two HTTP iframe hops', [row['cookie'] for row in hits], ['', '', ''])
        check('discard cookies from both descendants', value(root, 'document.cookie'), 'root_private=seed')
        first = open_frame(root, 'outer')
        second = open_frame(middle, 'inner')
        check('open_frame reuses and identifies both isolated levels',
              [first['session'], first['parent_session'], second['session'], second['parent_session'], paths()],
              [middle, root, child, middle, ['/top', '/middle', '/leaf']])
        check('script from an eligible child runs inside only that document',
              [value(child, 'globalThis.leafScriptRan'), value(middle, 'typeof leafScriptRan')], ['true', 'undefined'])
        tool('set_viewport', session=root, width=320, height=180)
        middle_png, _ = capture_png(tool, middle)
        old, before = capture_point(root)
        old_read = tool('read_png', session=middle, frame=middle_png['frame'], offset=0, length=1)
        check('private nested capture preserves middle public PNG', json.loads(old_read['page']['result'])['frame'], middle_png['frame'])
        clicked_page = tool('click_at', session=root, frame=old['frame'], x=POINT[0], y=POINT[1])
        check('root screenshot point activates the leaf with immediate owner metadata',
              [clicked_page['session'], clicked_page['parent_session']], [child, middle])
        check('leaf mutation rejects a stale root coordinate', reject('click_at', 'stale PNG frame revision',
              session=root, frame=old['frame'], x=POINT[0], y=POINT[1]))
        _, after = capture_point(root)
        shared = dict(heading=value(child, 'document.querySelector("h1").textContent'),
                      clicked=value(child, 'document.querySelector("#hit").getAttribute("data-hit")'),
                      before=before, after=after)
        check('shared nested content, pixels and click result', shared, SHARED)
        check('root snapshots cannot use an iframe-private reference',
              reject('click', 'stale or foreign reference', session=root, ref=ref(second, 'hit')))

        value(root, 'setTimeout(() => document.querySelector("#outer").remove(), 20)')
        time.sleep(.2)
        check('idle removal of an outer frame denies leaf navigation before network',
              reject('navigate', 'stale iframe session', session=child, url=origin+'/forbidden'))
        check('idle revocation retires both handles and stops the denied request',
              [reject('snapshot','unknown session',session=middle), reject('snapshot','unknown session',session=child), '/forbidden' in paths()],
              [True, True, False])
        close(root)

        top = parent('/resize-root')
        root = top['session']
        _, child = nested(top)
        initial = value(child, 'innerWidth')
        value(root, 'document.querySelector("#outer").style.width="280px"')
        check('leaf layout synchronizes outer viewport changes through each level',
              [initial, value(child, 'innerWidth')], ['90','140'])
        close(root)

        top = parent('/lazy-root')
        first, = top['iframe_loads']
        check('nested lazy frame remains deferred outside its own viewport', first.get('iframe_loads', []), [])
        scrolled = tool('scroll', session=first['session'], x=0, y=435)
        seen, = scrolled['iframe_loads']
        check('scrolling the intermediate document starts its lazy leaf', value(seen['session'], 'document.title'), 'Leaf title')
        close(top['session'])

        top = parent('/top', automatic_frames=False)
        root = top['session']
        check('manual mode suppresses all automatic iframe attachments', top.get('iframe_loads', []), [])
        middle = open_frame(root, 'outer')['session']
        check('manual open keeps automatic loading disabled for descendants', paths()[-1], '/middle')
        child = open_frame(middle, 'inner')['session']
        check('manual nested session can read the descendant', value(child,'document.title'), 'Leaf title')
        close(middle)
        check('closing an intermediate session retires its leaf', reject('snapshot','unknown session',session=child))
        close(root)

        top = parent('/depth-root')
        root = top['session']
        middle, child = nested(top)
        third, = top['iframe_loads'][0]['iframe_loads'][0]['iframe_loads']
        check('four-worker cap bounds automatic depth', [paths()[-4:], third.get('iframe_loads', [])],
              [['/depth-root','/depth-one','/depth-two','/depth-three'], []])
        tool('snapshot', session=child)
        spare = tool('session_create')['session']
        check('claiming a leaf protects its ancestor chain during admission',
              [value(middle,'location.pathname'), value(child,'location.pathname'),
               reject('snapshot','unknown session',session=third['session'])], ['/depth-one','/depth-two',True])
        close(spare)
        result = tool('navigate', session=root, url=origin+'/new-root')
        check('top-level navigation retires the entire nested subtree in one call',
              [result['page']['url'], reject('snapshot','unknown session',session=middle),
               reject('snapshot','unknown session',session=child)], [origin+'/new-root',True,True])
        close(root)

        top = parent('/repeat')
        check('source equal to an ancestor without its fragment is blocked before a second GET',
              ['repeats an ancestor' in top['iframe_loads'][0]['error'], paths().count('/repeat')], [True,1])
        close(top['session'])

        top = parent('/cross')
        errors = [nested_load['error'] for outer in top['iframe_loads'] for nested_load in outer.get('iframe_loads', [])]
        check('leaf embedding policy checks the root origin as well as its same-origin immediate parent',
              [any('child CSP' in e for e in errors), any('X-Frame-Options' in e for e in errors),
               sorted(paths()[-5:])], [True,True,sorted(['/cross','/csp-middle','/csp-leaf','/xfo-middle','/xfo-leaf'])])
        close(top['session'])

        top = parent('/cross-navigation')
        _, child = nested(top)
        check('nested autonomous navigation retains the complete embedding policy',
              reject('navigate','X-Frame-Options',session=child,url=remote+'/xfo-leaf'))
        recovered = tool('navigate', session=child, url=remote+'/bench-leaf')
        check('a denied leaf navigation can recover with the same isolated session',
              [recovered['session'], recovered['page']['url']], [child, remote+'/bench-leaf'])
        close(top['session'])

        top = parent('/opaque')
        check('an opaque sandboxed ancestor cannot satisfy SAMEORIGIN',
              'X-Frame-Options' in top['iframe_loads'][0]['iframe_loads'][0]['error'])
        close(top['session'])
        top = parent('/sandbox')
        _, child = nested(top)
        check('sandbox restrictions on script and form navigation are inherited',
              [value(child,'typeof leafScriptRan'), reject('click','form navigation blocked',session=child,
               ref=ref(tool('snapshot', session=child),'submit')), '/forbidden' in paths()],
              ['undefined',True,False])
        close(top['session'])

        live_url = None
        if live:
            top = parent('/public-root')
            _, child = nested(top)
            result = tool('snapshot', session=child)['page']
            live_url = result['url']
            check('real HTTPS leaf uses the broker at the second level',
                  [live_url,result['snapshot']['title']], [LIVE_CHILD,'Example Domain'])
            close(top['session'])
        return dict(output=shared, live=live_url)
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--live', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    inputs = (Path(__file__), binary, binary.with_name('rook-worker'))

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in inputs}

    before = pins()
    hits, checks, references = [], [], {}
    report = dict(input_sha256=before, checks=checks, requests=hits, references=references,
                  generated_utc=datetime.now(timezone.utc).isoformat())
    try:
        with ExitStack() as stack:
            remote = stack.enter_context(fixtures(hits, {}))
            origin = stack.enter_context(fixtures(hits, dict(remote=remote)))
            report['rook'] = run_rook(binary, origin, remote, hits, checks, args.live)
        if args.references:
            for engine in ('chrome', 'firefox'):
                with fixtures([], {}) as origin:
                    references[engine] = run_reference(engine, binary, origin)
        report['inputs_unchanged'] = before == pins()
        require(report['inputs_unchanged'], 'Nested iframe inputs drifted')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{len(checks)} nested iframe checks passed')


if __name__ == '__main__':
    main()
