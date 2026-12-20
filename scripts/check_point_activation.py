#!/usr/bin/env python3
"""Compare coordinate click activation against Chrome and Firefox."""
import argparse
import json
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading
import time
from urllib.parse import urlsplit

from check_animation_frames import rook_tool
from check_svg_paint import capture
from reference_browser import ReferenceBrowser
from reference_inputs import inputs, require

FIXTURE = Path(__file__).resolve().parents[1] / "benchmarks/fixtures/point-activation.html"
CASES = {
    "nested": (8, "label", "/destination", "target=label", ""),
    "direct": (100, "link", "/destination", "target=link", ""),
    "move": (8, "label", "/destination", "target=label", ""),
    "slotted": (8, "label", "/destination", "target=label", ""),
    "submit": (8, "label", "/submit", "", "go=1"),
    "cancel": (8, "label", "/start", "cancel", None),
}


class Server:
    def __init__(self):
        self.requests = []
        self.lock = threading.Lock()
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def respond(self, method, body):
                url = urlsplit(self.path)
                agent = self.headers.get("User-Agent", "")
                engine = "firefox" if "Firefox/" in agent else "chrome" if "Chrome/" in agent else "rook"
                with owner.lock:
                    owner.requests.append(dict(engine=engine, method=method, path=url.path,
                                               query=url.query, body=body))
                content = FIXTURE.read_bytes() if url.path == "/start" else b"<!doctype html><title>Destination</title>"
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(content)))
                self.end_headers()
                self.wfile.write(content)

            def do_GET(self):
                self.respond("GET", "")

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                if not 0 <= length <= 1024:
                    self.send_error(400)
                    return
                self.respond("POST", self.rfile.read(length).decode("utf-8"))

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.origin = f"http://127.0.0.1:{self.server.server_port}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()


def click(browser, x, y):
    if browser.engine == "rook":
        _, frame = capture(browser, width=1280, height=720)
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=x, y=y)
        require(reply["page"]["ok"], reply)
    elif browser.engine == "chrome":
        for kind in ("mousePressed", "mouseReleased"):
            browser.client.call("Input.dispatchMouseEvent", {
                "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1,
            }, browser.session)
    else:
        browser.client.call("input.performActions", {
            "context": browser.client.context,
            "actions": [{
                "type": "pointer", "id": "mouse", "parameters": {"pointerType": "mouse"},
                "actions": [{"type": "pointerMove", "x": x, "y": y, "duration": 0},
                            {"type": "pointerDown", "button": 0}, {"type": "pointerUp", "button": 0}],
            }],
        })


def ready(browser, expected_path):
    deadline = time.monotonic() + 2
    last = None
    while time.monotonic() < deadline:
        try:
            last = json.loads(browser.evaluate("JSON.stringify([location.pathname,location.search,"
                                               "document.body?.dataset.clickTarget ?? null,document.readyState])"))
            if last[0] == expected_path and last[3] == "complete":
                return last
        except (RuntimeError, ValueError, KeyError):
            pass
        time.sleep(.03)
    return last


def workflow(browser, server):
    rows = {}
    for name, (x, target, path, query, body) in CASES.items():
        browser.navigate(f"{server.origin}/start?{name}")
        hit = browser.evaluate(f"document.elementFromPoint({x}, 10).id")
        require(hit == target, (browser.engine, name, hit, target))
        with server.lock:
            before = len(server.requests)
        click(browser, x, 10)
        actual = ready(browser, path)
        with server.lock:
            requests = [item for item in server.requests[before:]
                        if item["path"] in ("/destination", "/submit", "/wrong")]
        expected = [dict(engine=browser.engine, method="POST" if name == "submit" else "GET",
                         path=path, query=query, body=body)] if body is not None else []
        rows[name] = dict(hit=hit, actual=actual, requests=requests, expected=expected)
        require(actual and actual[:2] == [path, "?" + query if query else ""],
                (browser.engine, name, rows[name]))
        require(requests == expected, (browser.engine, name, rows[name]))
        if name == "cancel":
            require(actual[2] == target, (browser.engine, name, rows[name]))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    server = Server()
    results = {}
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, server.origin)
            row = results[engine] = dict(version=browser.metadata)
            try:
                row["cases"] = workflow(browser, server)
            finally:
                row["cleanup"] = browser.close()
            require(row["cleanup"]["clean_exit"], (engine, row["cleanup"]))
    finally:
        server.close()
        args.output.write_text(json.dumps(dict(pins=pins, engines=results, requests=server.requests), indent=2) + "\n")
    require(inputs(args.rook) == pins, "Browser inputs changed")
    print("Matched 6 coordinate activation cases in Rook, Chrome and Firefox")


if __name__ == "__main__":
    main()
