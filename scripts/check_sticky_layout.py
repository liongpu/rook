#!/usr/bin/env python3
"""Compare sticky geometry, paint and point activation on the same HTTP document."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_animation_frames import rook_tool
from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "sticky-layout.html"
NODES = ("root-sticky", "grid-sticky", "inner-sticky", "end-sticky")
SIZES = ((55, 24), (70, 24), (52, 24), (30, 24))
STAGES = {
    "initial": (None, ((4, 100), (0, 340), (0, 530), (112, 640))),
    "root-sticks": ("window.scrollTo(0,150)", ((4, 10), (0, 190), (0, 380), (112, 490))),
    "root-released": ("window.scrollTo(0,375)", ((4, -59), (0, 14), (0, 155), (112, 265))),
    "grid-sticks-beyond-area": ("window.scrollTo(0,410)", ((4, -94), (0, 14), (0, 120), (112, 230))),
    "grid-released": ("window.scrollTo(0,500)", ((4, -184), (0, -34), (0, 30), (112, 140))),
    "nested-sticks": ("window.scrollTo(0,0);document.getElementById('scroller').scrollTo(0,90)",
                      ((4, 100), (0, 340), (0, 500), (112, 640))),
    "nested-released": ("document.getElementById('scroller').scrollTo(0,120)",
                        ((4, 100), (0, 340), (0, 486), (112, 640))),
    "end-released": ("document.getElementById('end-port').scrollTo(150,110)",
                     ((4, 100), (0, 340), (0, 486), (-15, 568))),
}
POINTS = {
    "root-sticks": {(8, 14): ("root-sticky", [229, 51, 64, 255]),
                    (10, 193): ("grid-sticky", [36, 92, 202, 255]),
                    (117, 495): ("end-sticky", [36, 92, 202, 255])},
    "nested-released": {(5, 488): ("second", [225, 229, 239, 255]),
                        (5, 493): ("inner-sticky", [19, 161, 90, 255]),
                        (5, 512): ("tail-inner", [238, 238, 238, 255])},
}


def workflow(browser, png):
    geometry, images, pixels = {}, {}, {}
    clicked = None
    for stage, (action, positions) in STAGES.items():
        if action:
            browser.evaluate(action)
        actual = json.loads(browser.evaluate(f"""JSON.stringify({json.dumps(NODES)}.map(id => {{
            const {{x,y,width,height}} = document.getElementById(id).getBoundingClientRect();
            return [x,y,width,height];
        }}))"""))
        expected = [[*position, *size] for position, size in zip(positions, SIZES, strict=True)]
        require(actual == expected, (browser.engine, stage, actual, expected))
        geometry[stage] = actual
        if stage not in POINTS:
            continue
        if browser.engine == "chrome":
            # A CDP clip uses page coordinates. Capture the current viewport after root scroll.
            screenshot = browser.client.call("Page.captureScreenshot", {
                "format": "png", "fromSurface": True, "captureBeyondViewport": False,
            }, browser.session)
            raw, frame = base64.b64decode(screenshot["data"], validate=True), None
        else:
            raw, frame = capture(browser, width=240, height=715)
        decoded = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
        samples = POINTS[stage]
        targets = json.loads(browser.evaluate(f"JSON.stringify({json.dumps(list(samples))}.map("
                                              "([x,y]) => document.elementFromPoint(x,y)?.id))"))
        points = []
        for ((x, y), (name, rgba)), hit in zip(samples.items(), targets, strict=True):
            at = (y * decoded["width"] + x) * 4
            actual = list(decoded["rgba"][at:at + 4])
            require(actual == rgba and hit == name, (browser.engine, stage, x, y, hit, actual))
            points.append(dict(x=x, y=y, hit=hit, rgba=actual))
        pixels[stage] = points
        if frame is not None and stage == "root-sticks":
            reply = rook_tool(browser, "click_at", frame=frame["frame"], x=8, y=14)
            clicked = browser.evaluate("document.documentElement.dataset.stickyClick")
            require(reply["page"]["ok"] and clicked == "root-sticky", (reply, clicked))
        path = png.with_stem(f"{png.stem}-{stage}")
        path.write_bytes(raw)
        images[stage] = dict(path=str(path), sha256=hashlib.sha256(raw).hexdigest())
    return dict(geometry=geometry, points=pixels, clicked=clicked, png=images)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/sticky-layout.json"))
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    fixtures = Fixtures()
    results, versions, cleanup = {}, {}, {}
    failure = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                versions[engine] = browser.metadata
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                png = args.output.with_name(f"{args.output.stem}-{engine}.png")
                results[engine] = workflow(browser, png)
            finally:
                cleanup[engine] = browser.close()
    except Exception as error:
        failure = repr(error)
    finally:
        fixtures.close()
    unchanged = pins == inputs(args.rook)
    transfers = {engine: fixtures.counts(engine).get("/" + FIXTURE, 0) for engine in cleanup}
    args.output.write_text(json.dumps({**pins, "inputs_unchanged": unchanged, "versions": versions,
                                       "cleanup": cleanup, "transfers": transfers,
                                       "fatal_error": failure, "results": results}, indent=2) + "\n")
    require(unchanged and failure is None and len(transfers) == 3
            and all(n == 1 for n in transfers.values()), failure or transfers)
    require(all(row["clean_exit"] for row in cleanup.values()), cleanup)
    print(f"Three browsers match four sticky rectangles through {len(STAGES)} scroll stages and six paint/hit points.")


if __name__ == "__main__":
    main()
