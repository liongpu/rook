#!/usr/bin/env python3
"""Compare containing blocks, positioned paint, scroll projection and native activation."""
import argparse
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

FIXTURE = "positioned-layout.html"
EXPECTED = {
    "outer": [0, 0, 248, 138],
    "clipper": [14, 14, 60, 50],
    "negative": [14, 14, 100, 28],
    "escape": [136, 36, 40, 20],
    "overlay": [148, 40, 18, 14],
    "stretch": [12, 112, 220, 14],
    "scroller": [0, 148, 200, 80],
    "scrolled": [36, 258, 42, 20],
    "fixed": [280, 15, 36, 24],
    "grid": [0, 238, 220, 80],
    "first": [0, 238, 60, 30],
    "second": [70, 238, 150, 30],
    "third": [0, 278, 60, 40],
    "grid-action": [80, 283, 130, 30],
    "flex": [0, 328, 240, 50],
    "flex-static": [105, 343, 30, 20],
}
POINTS = {
    (20, 25): ("clipper", (19, 161, 90, 255)),
    (95, 25): ("negative", (229, 51, 64, 255)),
    (142, 44): ("escape", (36, 92, 202, 255)),
    (155, 47): ("overlay", (229, 51, 64, 255)),
    (24, 117): ("stretch", (19, 161, 90, 255)),
    (53, 195): ("scrolled", (36, 92, 202, 255)),
    (300, 25): ("fixed", (229, 51, 64, 255)),
    (90, 294): ("grid-action", (19, 161, 90, 255)),
    (112, 350): ("flex-static", (36, 92, 202, 255)),
}


def rect(browser, selector):
    return json.loads(browser.evaluate(f"""JSON.stringify((() => {{
        const {{x,y,width,height}} = document.querySelector({json.dumps(selector)}).getBoundingClientRect();
        return [x,y,width,height];
    }})())"""))


def workflow(browser, png):
    geometry = {name: rect(browser, '#' + name) for name in EXPECTED}
    for name, expected in EXPECTED.items():
        require(all(abs(a - b) <= .032 for a, b in zip(geometry[name], expected, strict=True)),
                (browser.engine, name, geometry[name], expected))
    scroll_height = browser.evaluate("document.getElementById('scroller').scrollHeight")
    require(str(scroll_height) == "180", (browser.engine, scroll_height))
    browser.evaluate("document.getElementById('scroller').scrollTo(0,75)")
    require(rect(browser, "#scrolled") == [36, 183, 42, 20], (browser.engine, rect(browser, "#scrolled")))
    require(rect(browser, "#fixed") == EXPECTED["fixed"], browser.engine)
    raw, frame = capture(browser, width=330, height=390)
    image = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
    pixels = {}
    for (x, y), (name, rgba) in POINTS.items():
        at = (y * image["width"] + x) * 4
        actual = list(image["rgba"][at:at + 4])
        require(actual == list(rgba), (browser.engine, name, actual, rgba))
        require(browser.evaluate(f"document.elementFromPoint({x},{y}).id") == name,
                (browser.engine, name, x, y))
        pixels[name] = actual
    clicked = None
    if frame:
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=90, y=294)
        require(reply["page"]["ok"], "Grid absolute point click failed")
        clicked = browser.evaluate("document.documentElement.dataset.positionedAction")
        require(clicked == "grid-action", clicked)
    browser.evaluate("window.scrollTo(0,120)")
    projected = {name: rect(browser, '#' + name) for name in ("escape", "fixed", "scrolled")}
    require(projected == {"escape": [136, -84, 40, 20], "fixed": EXPECTED["fixed"],
                          "scrolled": [36, 63, 42, 20]}, (browser.engine, projected))
    png.write_bytes(raw)
    return dict(geometry=geometry, pixels=pixels, clicked=clicked, projected=projected,
                png=dict(path=str(png), sha256=hashlib.sha256(raw).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/positioned-layout.json"))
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
    args.output.write_text(json.dumps({**pins, "inputs_unchanged": unchanged,
                                       "versions": versions, "cleanup": cleanup,
                                       "transfers": transfers, "fatal_error": failure,
                                       "results": results}, indent=2) + "\n")
    require(unchanged and failure is None and all(n == 1 for n in transfers.values()), failure or transfers)
    require(all(row["clean_exit"] for row in cleanup.values()), cleanup)
    print(f"Three browsers match {len(EXPECTED)} positioned rectangles and {len(POINTS)} paint/hit points.")


if __name__ == "__main__":
    main()
