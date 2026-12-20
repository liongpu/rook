#!/usr/bin/env python3
"""Compare CSS image mask paint and verify the typed network path on owned HTTP."""
import argparse
import base64
import hashlib
import json
import re
from pathlib import Path
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from check_animation_frames import rook_tool
from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import inputs, require

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "benchmarks/fixtures/css-mask.html"

LEFT = b'<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 40 40"><path d="M0 0H20V40H0Z"/></svg>'
RIGHT = LEFT.replace(b'M0 0H20V40H0Z', b'M20 0H40V40H20Z')
WIDE = b'<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><path d="M0 0H40V20H0Z"/></svg>'
LUMA = b'<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><path fill="white" d="M20 0H40V40H20Z"/><path d="M0 0H20V40H0Z"/></svg>'
NESTED = b'<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><image href="/nested.svg" width="40" height="40"/></svg>'

WHITE = [255, 255, 255, 255]
RED = [255, 0, 0, 255]
GREEN = [0, 255, 0, 255]
BLUE = [0, 0, 255, 255]
BLACK = [0, 0, 0, 255]
POINTS = {
    (7, 7): BLACK, (30, 20): GREEN,
    (50, 20): WHITE, (70, 20): RED,
    (90, 6): WHITE, (90, 20): BLUE, (90, 34): WHITE,
    (125, 7): RED, (135, 7): WHITE, (145, 28): RED, (155, 28): WHITE,
    (165, 20): WHITE, (185, 20): RED,
    (207, 20): WHITE, (247, 20): WHITE,
}


class Origin:
    def __init__(self):
        self.requests = []
        self.engine = None
        self.cross_origin = None
        self.early_sheet_sent = threading.Event()
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                owner.requests.append(dict(engine=owner.engine, path=self.path,
                                           origin=self.headers.get("Origin"),
                                           cookie=self.headers.get("Cookie")))
                if self.path == "/cors.html":
                    self.send_response(200)
                    self.send_header("Content-Security-Policy", "default-src 'none'; img-src http:; style-src 'unsafe-inline'")
                    mime = "text/html"
                    body = (f"<!doctype html><style>body{{margin:0}} i{{display:block;width:40px;height:40px;"
                            f"background-color:red;mask-size:cover}}#allowed{{mask-image:url({owner.cross_origin}/allow.svg)}}"
                            f"#denied{{mask-image:url({owner.cross_origin}/deny.svg)}}</style>"
                            "<i id=allowed></i><i id=denied></i>").encode()
                elif self.path in ("/allow.svg", "/deny.svg"):
                    self.send_response(200)
                    if self.path == "/allow.svg":
                        self.send_header("Access-Control-Allow-Origin", "*")
                    mime, body = "image/svg+xml", LEFT
                elif self.path == "/css-mask.html":
                    self.send_response(200)
                    mime, body = "text/html; charset=utf-8", FIXTURE.read_bytes()
                    script = re.search(rb"<script>(.*?)</script>", body, re.S).group(1)
                    digest = base64.b64encode(hashlib.sha256(script).digest()).decode()
                    self.send_header("Content-Security-Policy", "default-src 'none'; img-src 'self'; "
                                     f"style-src 'self' 'unsafe-inline'; script-src 'sha256-{digest}'")
                    self.send_header("Set-Cookie", "mask-test=owned; SameSite=Strict; Path=/")
                elif self.path in ("/entry.css", "/cross-redirect.svg"):
                    self.send_response(302)
                    self.send_header("Location", "/final/palette/main.css" if self.path == "/entry.css"
                                     else owner.cross_origin + "/blocked.svg")
                    self.end_headers()
                    return
                elif self.path == "/final/palette/main.css":
                    self.send_response(200)
                    mime, body = "text/css", b'@import "nested/leaf.css"; #base { mask-size: cover; }'
                elif self.path == "/final/palette/nested/leaf.css":
                    self.send_response(200)
                    mime, body = "text/css", b'#base { --source: url(right.svg); mask-image: var(--source); }'
                elif self.path == "/stylesheet-settle.html":
                    self.send_response(200)
                    mime = "text/html"
                    body = (b'<!doctype html><head><link rel="stylesheet" href="/settle-early.css">'
                            b'<link rel="stylesheet" href="/settle-late.css"></head>'
                            b'<body style="margin:0"><div id="settled"></div></body>')
                elif self.path == "/settle-early.css":
                    self.send_response(200)
                    mime = "text/css"
                    body = (b'#settled { width:40px; height:40px; background-color:red; mask-size:cover;'
                            b'mask-image:url(/provisional.svg); }')
                elif self.path == "/settle-late.css":
                    if not owner.early_sheet_sent.wait(timeout=2):
                        self.send_error(503)
                        return
                    time.sleep(.35)
                    self.send_response(200)
                    mime, body = "text/css", b'#settled { mask-image:url(/settled.svg); }'
                else:
                    body = {"/left.svg": LEFT, "/final/palette/nested/right.svg": RIGHT,
                            "/wide.svg": WIDE, "/luma.svg": LUMA, "/bad.svg": NESTED,
                            "/blocked.svg": LEFT, "/hidden.svg": LEFT, "/nested.svg": LEFT,
                            "/provisional.svg": LEFT, "/settled.svg": RIGHT}.get(self.path)
                    if body is None:
                        self.send_error(404)
                        return
                    self.send_response(200)
                    mime = "image/svg+xml"
                self.send_header("Content-Type", mime)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                if self.path == "/settle-early.css":
                    owner.early_sheet_sent.set()

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.origin = f"http://127.0.0.1:{self.server.server_port}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()


def workflow(browser, path):
    require(browser.evaluate('document.elementFromPoint(51,20).id') == "base",
            (browser.engine, "mask must not change geometric hit testing"))
    require(browser.evaluate('getComputedStyle(document.querySelector("#base")).maskImage')
            == f'url("{browser.origin}/final/palette/nested/right.svg")', (browser.engine, "winning URL base"))
    png, frame = capture(browser, width=280, height=52)
    rgba = decode_png(png, frame, allow_rgb=frame is None, reconstruct=True)
    samples = {}
    for (x, y), color in POINTS.items():
        at = (y * rgba["width"] + x) * 4
        pixel = list(rgba["rgba"][at:at + 4])
        require(pixel == color, (browser.engine, (x, y), pixel, color))
        samples[f"{x},{y}"] = pixel
    if frame:
        # The transparent part of the pseudo still belongs to the originating element.
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=30, y=20)
        require(reply["page"]["ok"], reply)
        require(browser.evaluate("document.body.dataset.clicked") == "hero", "mask click/hit target")
    path.write_bytes(png)
    return dict(samples=samples, png=dict(path=str(path), sha256=hashlib.sha256(png).hexdigest()))


def check_initial_stylesheets(browser, origin):
    first_request = len(origin.requests)
    completed = browser.navigate(origin.origin + "/stylesheet-settle.html")["page"]
    require(completed["document_complete"] and completed["http_status"] == 200, completed)
    requests = [row["path"] for row in origin.requests[first_request:]]
    require(all(requests.count(path) == 1 for path in ("/settle-early.css", "/settle-late.css", "/settled.svg")),
            requests)
    require("/provisional.svg" not in requests, requests)
    png, frame = capture(browser, width=40, height=40)
    rgba = decode_png(png, frame, allow_rgb=False, reconstruct=True)
    pixels = []
    for x in (10, 30):
        offset = (20 * rgba["width"] + x) * 4
        pixels.append(list(rgba["rgba"][offset:offset + 4]))
    require(pixels == [WHITE, RED], pixels)
    return dict(document_complete=True, requests=requests, pixels=pixels)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    server = Origin()
    cross = Origin()
    server.cross_origin = cross.origin
    results, cleanup = {}, {}
    try:
        for engine in ("rook", "chrome", "firefox"):
            server.engine = cross.engine = engine
            browser = ReferenceBrowser(engine, args.rook, server.origin, additional_origins=(cross.origin,))
            results[engine] = dict(version=browser.metadata)
            try:
                browser.navigate(server.origin + "/css-mask.html")
                results[engine].update(workflow(browser, args.output.with_name(f"{args.output.stem}-{engine}.png")))
                browser.navigate(server.origin + "/cors.html")
                png, frame = capture(browser, width=64, height=96)
                rgba = decode_png(png, frame, allow_rgb=frame is None, reconstruct=True)
                measured = []
                for x, y in [(7, 7), (30, 20), (7, 47)]:
                    at = (y * rgba["width"] + x) * 4
                    measured.append(list(rgba["rgba"][at:at + 4]))
                require(measured == [RED, WHITE, WHITE], (engine, "anonymous CORS", measured))
                results[engine]["cross_origin_samples"] = measured
                if engine == "rook":
                    results[engine]["initial_stylesheets"] = check_initial_stylesheets(browser, server)
            finally:
                cleanup[engine] = browser.close()
    finally:
        server.close()
        cross.close()
        unchanged = pins == inputs(args.rook)
        args.output.write_text(json.dumps(dict(pins=pins, inputs_unchanged=unchanged, results=results,
                                              requests=server.requests, cross_origin_requests=cross.requests, cleanup=cleanup), indent=2) + "\n")
    require(unchanged and all(c["clean_exit"] for c in cleanup.values()), cleanup)
    require(sum(r["engine"] == "rook" and r["path"] == "/css-mask.html" for r in server.requests) == 1,
            "an empty URL must not reload the current document")
    rook = [r for r in server.requests if r["engine"] == "rook" and r["path"].endswith(".svg")]
    require({r["path"] for r in rook} == {"/left.svg", "/final/palette/nested/right.svg", "/wide.svg",
                                         "/luma.svg", "/bad.svg", "/cross-redirect.svg", "/settled.svg"}, rook)
    require(all(r["origin"] == server.origin and r["cookie"] is None for r in rook), rook)
    cross_rook = [r for r in cross.requests if r["engine"] == "rook"]
    require(sorted(r["path"] for r in cross_rook) == ["/allow.svg", "/deny.svg"], cross_rook)
    require(all(r["origin"] == server.origin and r["cookie"] is None for r in cross_rook), cross_rook)
    print("Rook, Chrome and Firefox match CSS mask pixels and geometric hits. Rook blocks the redirected, inactive and nested asset requests.")


if __name__ == "__main__":
    main()
