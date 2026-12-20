#!/usr/bin/env python3
"""Compare responsive child layout, captured pixels and clicks after iframe resize."""

import argparse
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
from mcp_client import McpToolError
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser

PARENT = '''<title>Responsive frame parent</title><style>
html,body{margin:0;background-color:#f0f0f0}
#target{position:absolute;display:block;left:18px;top:20px;width:50%;height:96px;border:2px solid #c02020}
</style><iframe id="target" src="__CHILD__"></iframe>'''
CHILD = '''<title>Responsive child</title><style>
html,body{margin:0}
#hit{position:absolute;left:12px;top:12px;width:78px;height:28px;border:0;padding:0;background-color:#2070e0}
@media (min-width:200px){
  #hit{left:160px;background-color:#e0a020}
}
</style><button id="hit" aria-label="child control" onclick="document.body.setAttribute('data-hit','yes')"></button>
<script>
window.childSizeQuery=matchMedia("(min-width: 200px)");
window.resizeEvents=[];
window.mediaEvents=[];
window.addEventListener("resize",()=>resizeEvents.push([innerWidth,innerHeight]));
childSizeQuery.addEventListener("change",event=>mediaEvents.push(event.matches));
</script>'''
BLUE = [32, 112, 224, 255]
ORANGE = [224, 160, 32, 255]
BG = [240, 240, 240, 255]
POINTS = [(38, 42), (192, 42)]
NARROW = [160, 96, False, 12, 78]
WIDE = [240, 96, True, 160, 78]
EXPECTED = dict(narrow=NARROW, wide=WIDE, pixels=[BG, ORANGE], click='yes',
                resize_events=[[240, 96]], media_events=[True])
STATE = '''[win.innerWidth,win.innerHeight,win.childSizeQuery.matches,
    doc.getElementById("hit").getBoundingClientRect().x,doc.getElementById("hit").getBoundingClientRect().width]'''
EVENTS = '[win.resizeEvents,win.mediaEvents]'


def fixture(requests):
    bodies = {
        '/parent': PARENT.replace('__CHILD__', '/child'),
        '/child': CHILD,
        '/location-parent': PARENT.replace('__CHILD__', '/location-child'),
        '/location-child': '''<title>Before resize</title><script>
            window.addEventListener("resize",()=>location.href="/after-resize");
        </script>''',
        '/after-resize': '<title>After resize</title>',
        '/pending-parent': PARENT.replace('__CHILD__', '/pending-child'),
        '/pending-child': '<title>Pending child</title><script>window.initialWidth=innerWidth</script>',
        '/live': PARENT.replace('__CHILD__', LIVE_CHILD),
    }

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append(dict(path=self.path, cookie=self.headers.get('Cookie', '')))
            body = bodies.get(self.path)
            if body is None:
                self.send_error(404)
                return
            payload = ('<!doctype html>' + body).encode()
            if self.path == '/pending-child':
                time.sleep(.55)
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Content-Length', str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
    return server(Handler)


def child_expression(expression, *, parent=False):
    prelude = ('const frame=document.getElementById("target");const win=frame.contentWindow;const doc=frame.contentDocument;'
               if parent else 'const win=window, doc=document;')
    return f'JSON.stringify((()=>{{{prelude}return {expression};}})())'


def reference_viewport(browser, width):
    if browser.engine == 'chrome':
        browser.client.call('Emulation.setDeviceMetricsOverride', dict(
            width=width, height=200, deviceScaleFactor=1, mobile=False), browser.session)
    else:
        browser.client.call('browsingContext.setViewport', dict(
            context=browser.client.context, viewport=dict(width=width, height=200), devicePixelRatio=1))


def run_reference(browser):
    reference_viewport(browser, 320)
    browser.navigate(browser.origin + '/parent')

    def evaluate(expression):
        return json.loads(browser.evaluate(child_expression(expression, parent=True)))

    before = evaluate(STATE)
    reference_viewport(browser, 480)
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        if evaluate(STATE) == WIDE and evaluate(EVENTS) == [[[240, 96]], [True]]:
            break
        time.sleep(.02)
    after = evaluate(STATE)
    events = evaluate(EVENTS)
    raw, _ = reference_capture(browser, width=480, height=200)
    image = decode_png(raw, allow_rgb=True, reconstruct=True)
    reference_click(browser, *POINTS[1])
    observed = evaluate('doc.body.getAttribute("data-hit")')
    result = dict(narrow=before, wide=after, pixels=[pixel(image,*point) for point in POINTS],
                  click=observed, resize_events=events[0], media_events=events[1])
    require(result == EXPECTED, (browser.engine, result, EXPECTED))
    return result


def run_rook(browser, checks, requests, live, save):
    owner = browser.session

    def tool(name, session=owner, **params):
        response = json.loads(browser.client.tool('rook_' + name, dict(session=session, **params)))
        require(response.get('page', {}).get('ok', True), response)
        return response

    def rejected(name, fragment, **params):
        try:
            tool(name, **params)
        except McpToolError as error:
            require(fragment in str(error), (name, fragment, str(error)))
            return True
        raise RuntimeError(f'{name} unexpectedly succeeded')

    def check(label, actual, expected=True):
        require(actual == expected, (label, actual, expected))
        checks.append(dict(name=label, correct=True, actual=actual, expected=expected))

    def evaluate(session, expression):
        output = tool('evaluate', session=session, source=child_expression(expression))
        return json.loads(output['page']['result'])

    def attach(parent):
        return tool('open_frame', ref=ref(parent, 'target'))

    def capture(session=owner):
        return capture_png(tool, session)

    def viewport(width):
        return tool('set_viewport', width=width, height=200)

    browser.navigate(browser.origin + '/parent')
    start = attach(viewport(320))
    child = start['session']
    before = evaluate(child, STATE)
    check('initial attached viewport and media state', before, NARROW)
    meta, png = capture()
    old_child, _ = capture(child)
    image = decode_png(png, meta, reconstruct=True)
    check('initial narrow pixels in parent', pixel(image, *POINTS[0]), BLUE)
    save('rook-narrow.png', png)
    old = tool('snapshot', session=child)
    viewport(480)
    check('parent resize expires old parent click frame', rejected(
        'click_at', 'stale PNG frame revision', frame=meta['frame'], x=38, y=42))
    check('child action applies resize before resolving its old ref', rejected(
        'click', 'stale or foreign reference', session=child, ref=ref(old, 'hit')))
    after = evaluate(child, STATE)
    check('live child reflow matches media and geometry', after, WIDE)
    resized = tool('snapshot', session=child)
    check('resize keeps child session and document generation',
          [resized['session'], resized['document']], [start['session'], start['document']])
    events = evaluate(child, EVENTS)
    check('native resize and matchMedia change fire once', events, [[[240,96]], [True]])
    viewport(480)
    check('same parent dimensions do not repeat child events', evaluate(child, EVENTS), events)
    check('old child PNG remains readable at its captured dimensions',
          json.loads(tool('read_png', session=child, frame=old_child['frame'], offset=0, length=1)['page']['result'])['width'],
          160)
    check('old child PNG rejects click after reflow', rejected(
        'click_at', 'stale PNG frame revision', session=child, frame=old_child['frame'], x=20, y=20))
    meta, data = capture()
    wide = decode_png(data, meta, reconstruct=True)
    pixels = [pixel(wide, *point) for point in POINTS]
    check('responsive child is painted instead of scaling a narrow screenshot', pixels, [BG, ORANGE])
    save('rook-wide.png', data)
    action = tool('click_at', frame=meta['frame'], x=192, y=42)
    check('new composited coordinate targets same child', [action['session'], action['parent_session']], [child,owner])
    clicked = evaluate(child, 'doc.body.getAttribute("data-hit")')
    check('wide control receives routed click', clicked, 'yes')

    tool('evaluate', source='document.querySelector("iframe").style.cssText="width:176px;height:110px"')
    fresh, pixels_data = capture()
    resized_image = decode_png(pixels_data, fresh, reconstruct=True)
    check('composition itself reflows without earlier child API access', pixel(resized_image, *POINTS[0]), BLUE)
    check('composition-triggered reflow used the new dimensions', evaluate(child,STATE),
          [176,110,False,12,78])
    check('same child was not fetched again on any resize',
          [hit for hit in requests if hit['path']=='/child'], [dict(path='/child',cookie='')])

    tool('evaluate', source='document.querySelector("iframe").style.width="0px"')
    check('a zero content width retains last usable child viewport', evaluate(child, STATE), [176,110,False,12,78])
    tool('evaluate', source='document.querySelector("iframe").style.cssText="width:220px;height:100px;top:500px"')
    check('offscreen iframe still reflows on a semantic operation', evaluate(child, STATE), [220,100,True,160,78])
    tool('set_viewport', session=child, width=110, height=95)
    tool('evaluate', source='document.querySelector("iframe").style.cssText="width:260px;height:96px"')
    check('explicit child size remains a session override', evaluate(child, STATE), [110,95,False,12,78])
    _m, _data = capture()
    check('composition also honors manual override', evaluate(child, STATE), [110,95,False,12,78])

    location = attach(tool('navigate', url=browser.origin + '/location-parent'))['session']
    viewport(500)
    navigated = tool('snapshot', session=location)
    check('a resize handler can navigate its own attached session',
          [navigated['page']['url'], navigated['page']['snapshot']['title'], navigated['viewport']['width']],
          [browser.origin + '/after-resize', 'After resize', 250])
    check('resize navigation stays out of parent context', browser.evaluate('location.pathname'), '/location-parent')

    tool('navigate', url=browser.origin + '/pending-parent')
    pending = tool('evaluate', source='setTimeout(()=>document.querySelector("iframe").style.width="220px",250)')
    pending_child = attach(pending)
    check('first child script sees parent geometry changed during network load',
          evaluate(pending_child['session'], 'win.initialWidth'), 220)

    public_page = None
    if live:
        document = attach(tool('navigate', url=browser.origin + '/live'))
        public = document['session']
        viewport(400)
        result = tool('snapshot', session=public)
        check('existing public HTTPS iframe reflows in its current document',
              [result['page']['url'], result['viewport'], result['document']],
              [LIVE_CHILD, dict(width=200,height=96), document['document']])
        public_page = result['page']['url']
    return dict(output=dict(narrow=before, wide=after, pixels=pixels, click=clicked,
                           resize_events=events[0], media_events=events[1]), live=public_page)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--artifacts', type=Path)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--live', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    paths = (Path(__file__), binary, binary.with_name('rook-worker'))

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in paths}

    checks, references, requests, cleanup, images = [], {}, {}, {}, {}
    before = pins()
    report = dict(input_sha256=before, checks=checks, references=references, requests=requests, cleanup=cleanup,
                  screenshots=images, generated_utc=datetime.now(timezone.utc).isoformat())

    def save(name, data):
        if args.artifacts:
            args.artifacts.mkdir(parents=True, exist_ok=True)
            path = args.artifacts/name
            path.write_bytes(data)
            images[str(path)] = sha256(data).hexdigest()

    try:
        for engine in ('rook','chrome','firefox') if args.references else ('rook',):
            requests[engine] = []
            with fixture(requests[engine]) as origin:
                browser = ReferenceBrowser(engine, binary, origin, automatic_frames=False)
                try:
                    if engine == 'rook':
                        report['rook'] = run_rook(browser,checks,requests[engine],args.live,save)
                    else:
                        references[engine] = dict(output=run_reference(browser), server=browser.metadata)
                finally:
                    cleanup[engine] = browser.close()
                    require(cleanup[engine]['clean_exit'], cleanup[engine])
        report['inputs_unchanged'] = before == pins()
        require(report['inputs_unchanged'], 'Iframe reflow inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(checks)} attached iframe reflow checks passed')


if __name__ == '__main__':
    main()
