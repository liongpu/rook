#!/usr/bin/env python3
"""Exercise embedded screenshot pixels and routed point activation over HTTP."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_iframe_open import LIVE_CHILD
from check_point_activation import click as reference_click
from check_session_open import ref, require, server
from check_svg_paint import capture as reference_capture
from mcp_client import McpToolError
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser

ROOT = Path(__file__).resolve().parents[1]
PHOTO = ROOT/'benchmarks/fixtures/images/noise.jpg'
PARENT = '''<title>Frame paint</title><style>
html,body{margin:0;background-color:#f0f0f0}
#port{position:absolute;left:20px;top:24px;width:120px;height:80px;overflow:hidden}
#extent{position:relative;height:180px}
#target{display:block;position:absolute;left:12px;top:30px;width:140px;height:90px;border:4px solid #c02020}
#peer{position:absolute;left:185px;top:25px;width:70px;height:35px;border:0}
#overlay{position:absolute;left:90px;top:74px;width:24px;height:28px;z-index:2;border:0;padding:0;background-color:#50c020}
</style><div id="port"><div id="extent"><iframe id="target" src="/child"></iframe></div></div>
<iframe id="peer" src="/peer"></iframe>
<button id="overlay" aria-label="parent overlay" onclick="document.body.setAttribute('data-overlay','clicked')"></button>'''
CHILD = '''<style>html,body{margin:0}
#child{position:absolute;left:18px;top:18px;width:92px;height:32px;border:0;padding:0;background-color:#2070e0}
#alpha{position:absolute;left:60px;top:4px;width:25px;height:10px;background-color:rgba(0,0,0,.5)}
#child[data-hit]{background-color:#e0a020}
</style><button id="child" aria-label="child control" onclick="this.setAttribute('data-hit','yes')"></button><div id="alpha"></div>'''
BG = [240, 240, 240, 255]
BLUE = [32, 112, 224, 255]
ORANGE = [224, 160, 32, 255]
POINTS = {
    'border': (34, 61),
    'transparent': (42, 65),
    'alpha': (102, 67),
    'child': (62, 87),
    'overlay': (100, 88),
    'bottom-clip': (65, 107),
    'right-clip': (145, 90),
    'peer': (200, 37),
}
EXPECTED = dict(zip(POINTS, ([192, 32, 32, 255], BG, [120, 120, 120, 255], BLUE,
                             [80, 192, 32, 255], BG, BG, [0, 144, 144, 255]), strict=True))


def fixture(requests):
    pages = {
        '/parent': PARENT,
        '/child': CHILD,
        '/peer': '<style>html{background-color:#009090}</style><title>Peer</title>',
        '/photo-parent': '<style>body{margin:0}iframe{display:block;border:0}</style>'
                         '<iframe id="target" src="/photo" width="512" height="512"></iframe>',
        '/photo': '<style>body{margin:0}img{display:block}</style><img src="/noise.jpg">',
        '/public': '<iframe id="target" src="' + LIVE_CHILD + '"></iframe>',
    }

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            path = self.path
            requests.append(path)
            if path in pages:
                payload, mime = ('<!doctype html>' + pages[path]).encode(), 'text/html; charset=utf-8'
            elif path == '/noise.jpg':
                payload, mime = PHOTO.read_bytes(), 'image/jpeg'
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(payload)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(payload)
    return server(Handler)


def pixel(image, x, y):
    offset = (y * image['width'] + x) * 4
    return list(image['rgba'][offset:offset + 4])


def samples(data, meta=None):
    image = decode_png(data, meta, allow_rgb=meta is None, reconstruct=True)
    return {name: pixel(image, x, y) for name, (x, y) in POINTS.items()}


def run_reference(browser, save):
    raw, _ = reference_capture(browser, width=300, height=180)
    colors = samples(raw)
    require(colors == EXPECTED, (browser.engine, colors, EXPECTED))
    save(browser.engine + '-before.png', raw)
    browser.evaluate('document.querySelector("#port").scrollTop=16')
    reference_click(browser, 62, 70)
    reference_click(browser, 100, 88)
    actual = json.loads(browser.evaluate("""JSON.stringify([
        document.querySelector("#target").contentDocument.querySelector("#child").getAttribute("data-hit"),
        document.body.getAttribute("data-overlay")
    ])"""))
    require(actual == ['yes', 'clicked'], (browser.engine, actual))
    data, _ = reference_capture(browser, width=300, height=180)
    after = pixel(decode_png(data, allow_rgb=True, reconstruct=True), 62, 70)
    require(after == ORANGE, (browser.engine, after))
    save(browser.engine + '-after.png', data)
    return dict(pixels=colors, click_result=actual, recolor=after)


def run_rook(browser, requests, checks, save, live):
    owner = browser.session

    def tool(name, session=owner, **params):
        response = json.loads(browser.client.tool('rook_' + name, dict(session=session, **params)))
        require(response.get('page', {}).get('ok', True), response)
        return response

    def check(name, actual, expected=True):
        require(actual == expected, (name, actual, expected))
        checks.append(dict(name=name, correct=True, actual=actual, expected=expected))

    def reject(name, fragment, **params):
        try:
            tool(name, **params)
        except McpToolError as error:
            return fragment in str(error)
        raise RuntimeError(f'{name} unexpectedly succeeded')

    def attach(page, node='target'):
        return tool('open_frame', ref=ref(page, node))['session']

    def navigate(path):
        return tool('navigate', url=browser.origin + path)

    def capture(session=owner):
        return capture_png(tool, session)

    def at(meta, x, y):
        return tool('click_at', frame=meta['frame'], x=x, y=y)

    tool('set_viewport', width=320, height=180)
    _, blank = capture()
    check('unopened frame displays its border with no child pixels', samples(blank)['child'], BG)
    check('parent capture does not fetch attachments', [p for p in requests if p in ('/child', '/peer')], [])
    latest = tool('snapshot')
    child = attach(latest)
    peer = attach(latest, 'peer')
    public_child, _ = capture(child)
    before, raw = capture()
    colors = samples(raw, before)
    check('two child surfaces match reference pixels', colors, EXPECTED)
    save('rook-before.png', raw)
    child_chunk = tool('read_png', session=child, frame=public_child['frame'], offset=0, length=1)
    check('composing privately preserves public child capture',
          json.loads(child_chunk['page']['result'])['frame'], public_child['frame'])
    check('parent screenshot has no new fetches', [p for p in requests if p in ('/child', '/peer')], ['/child', '/peer'])

    port = ref(tool('snapshot'), 'port')
    tool('scroll', ref=port, x=0, y=16)
    check('parent scroll expires old coordinate routing',
          reject('click_at', 'stale PNG frame revision', frame=before['frame'], x=62, y=87))
    scrolled, data = capture()
    check('child pixels follow native scroll projection',
          pixel(decode_png(data, scrolled, reconstruct=True), 62, 70), BLUE)
    result = at(scrolled, 62, 70)
    check('parent coordinate activates child session',
          [result['session'], result['parent_session']], [child, owner])
    check('changed child document expires captured point',
          reject('click_at', 'stale PNG frame revision', frame=scrolled['frame'], x=62, y=70))
    old = tool('read_png', frame=scrolled['frame'], offset=0, length=1)
    check('expired coordinate still permits immutable image read',
          json.loads(old['page']['result'])['frame'], scrolled['frame'])
    overlay = at(scrolled, 100, 88)
    check('occluding overlay receives parent click', overlay['session'], owner)
    actual = [
        tool('evaluate', session=child, source='document.querySelector("#child").getAttribute("data-hit")')['page']['result'],
        tool('evaluate', source='document.body.getAttribute("data-overlay")')['page']['result'],
    ]
    check('shared click results', actual, ['yes', 'clicked'])
    after, data = capture()
    recolor = pixel(decode_png(data, after, reconstruct=True), 62, 70)
    check('updated child pixels are visible in parent screenshot', recolor, ORANGE)
    save('rook-after.png', data)
    tool('session_close', session=child)
    check('old composite point cannot activate a closed child',
          reject('click_at', 'unknown session', frame=after['frame'], x=62, y=70))
    tool('session_close', session=peer)
    reopened, data = capture()
    check('closing attachments clears the next parent screenshot',
          pixel(decode_png(data, reopened, reconstruct=True), 62, 70), BG)

    tool('set_viewport', width=640, height=540)
    photo = attach(navigate('/photo-parent'))
    child_photo, raw_child = capture(photo)
    check('real photo crosses several private surface chunks', child_photo['bytes'] > 192 * 1024)
    photo_meta, raw_parent = capture()
    left = decode_png(raw_child, child_photo, reconstruct=True)
    right = decode_png(raw_parent, photo_meta, reconstruct=True)
    check('large child bitmap survives composition without pixel drift',
          [pixel(left, x, y) for x, y in [(5, 5), (85, 150), (275, 300)]],
          [pixel(right, x, y) for x, y in [(5, 5), (85, 150), (275, 300)]])
    tool('session_close', session=photo)
    live_result = None
    if live:
        tool('set_viewport', width=320, height=180)
        navigate('/public')
        _, empty = capture()
        public = attach(tool('snapshot'))
        result = tool('snapshot', session=public)
        _, visible = capture()
        check('live HTTPS document changes parent pixels',
              [result['page']['url'], empty != visible], [LIVE_CHILD, True])
        live_result = result['page']['url']
        save('rook-public.png', visible)
    return dict(pixels=colors, click_result=actual, recolor=recolor, live=live_result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--artifacts', type=Path)
    parser.add_argument('--references', action='store_true')
    parser.add_argument('--live', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    tracked = (Path(__file__), binary, binary.with_name('rook-worker'), PHOTO)

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest() for path in tracked}

    before = pins()
    results, cleanup, checks, requests, images = {}, {}, [], {}, {}

    def save(name, data):
        if args.artifacts is not None:
            args.artifacts.mkdir(parents=True, exist_ok=True)
            path = args.artifacts/name
            path.write_bytes(data)
            images[str(path)] = sha256(data).hexdigest()

    try:
        for engine in (('rook', 'chrome', 'firefox') if args.references else ('rook',)):
            hits = requests[engine] = []
            with fixture(hits) as origin:
                browser = ReferenceBrowser(engine, binary, origin, automatic_frames=False)
                try:
                    browser.navigate(origin + '/parent')
                    if engine == 'rook':
                        results[engine] = run_rook(browser, hits, checks, save, args.live)
                    else:
                        results[engine] = run_reference(browser, save)
                finally:
                    cleanup[engine] = browser.close()
                    require(cleanup[engine]['clean_exit'], cleanup[engine])
    finally:
        unchanged = before == pins()
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(dict(
            generated_utc=datetime.now(timezone.utc).isoformat(), input_sha256=before,
            inputs_unchanged=unchanged, results=results, checks=checks, requests=requests, cleanup=cleanup,
            screenshots=images,
        ), indent=2) + '\n')
    require(unchanged, 'Iframe composition inputs drifted')
    print(f'{len(checks)} iframe composition checks passed for {", ".join(results)}')


if __name__ == '__main__':
    main()
