#!/usr/bin/env python3
"""Verify grid track geometry, order, viewport pixels and native point activation."""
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

FIXTURE = "css-grid.html"
EXPECTED = {
    "named": [0, 0, 300, 90],
    "side": [0, 0, 50, 90],
    "heading": [55, 0, 245, 30],
    "transparent": [0, 0, 0, 0],
    "action": [55, 40, 245, 50],
    "dense": [0, 100, 100, 45],
    "wide-first": [0, 100, 65, 20],
    "wide-next": [0, 125, 65, 20],
    "hole": [70, 100, 30, 20],
    "columns": [0, 155, 160, 45],
    "c0": [0, 155, 35, 20],
    "c1": [0, 180, 35, 20],
    "c2": [45, 155, 45, 20],
    "aligned": [0, 210, 160, 80],
    "aligned-item": [90, 255, 40, 20],
    "overlap": [0, 300, 160, 22],
    "pre": [0, 300, 15, 22],
    "upper": [15, 300, 25, 22],
    "lower": [15, 300, 25, 22],
    "weighted": [0, 332, 141, 40],
    "weight-a": [0, 332, 34.25, 40],
    "weight-b": [36.25, 332, 34.25, 40],
    "weight-c": [72.5, 332, 68.5, 40],
}
COLORS = {
    "side": (229, 51, 64, 255),
    "heading": (36, 92, 202, 255),
    "action": (16, 160, 90, 255),
    "hole": (36, 92, 202, 255),
    "c2": (16, 160, 90, 255),
    "aligned-item": (36, 92, 202, 255),
    "upper": (16, 160, 90, 255),
}


def workflow(browser, png):
    geometry = json.loads(browser.evaluate(f"""JSON.stringify(Object.fromEntries(
        {json.dumps(list(EXPECTED))}.map(id => {{
            const {{x,y,width,height}} = document.getElementById(id).getBoundingClientRect();
            return [id,[x,y,width,height]];
        }})))"""))
    for name, expected in EXPECTED.items():
        actual = geometry[name]
        require(all(abs(a - b) <= 0.032 for a, b in zip(actual, expected, strict=True)),
                (browser.engine, name, actual, expected))
    raw, frame = capture(browser, width=320, height=390)
    image = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
    pixels = {}
    for name, rgba in COLORS.items():
        x, y, w, h = geometry[name]
        point = (int(x + w / 2), int(y + h / 2))
        at = (point[1] * image["width"] + point[0]) * 4
        actual = list(image["rgba"][at:at + 4])
        require(actual == list(rgba), (browser.engine, name, point, actual))
        require(browser.evaluate(f"document.elementFromPoint({point[0]}, {point[1]}).id") == name,
                (browser.engine, name, point))
        pixels[name] = actual
    clicked = None
    if frame:
        x, y, width, height = geometry["action"]
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=int(x + width / 2),
                          y=int(y + height / 2))
        require(reply["page"]["ok"], "grid point click failed")
        clicked = browser.evaluate("document.documentElement.dataset.gridAction")
        require(clicked == "action", clicked)
    mutation = json.loads(browser.evaluate("""JSON.stringify((() => {
        document.getElementById('dense').style.gridAutoFlow='row';
        const {x,y} = document.getElementById('hole').getBoundingClientRect();
        return [x,y];
    })())"""))
    require(mutation == [70, 125], (browser.engine, mutation))
    png.write_bytes(raw)
    return dict(geometry=geometry, pixels=pixels, clicked=clicked, mutation=mutation,
                png=dict(path=str(png), sha256=hashlib.sha256(raw).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/css-grid.json"))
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
                picture = args.output.with_name(f"{args.output.stem}-{engine}.png")
                results[engine] = workflow(browser, picture)
            finally:
                cleanup[engine] = browser.close()
    except Exception as error:
        failure = repr(error)
    finally:
        fixtures.close()
    unchanged = inputs(args.rook) == pins
    transfers = {e: fixtures.counts(e).get("/" + FIXTURE, 0) for e in cleanup}
    args.output.write_text(json.dumps({**pins, "inputs_unchanged": unchanged,
                                       "versions": versions, "cleanup": cleanup,
                                       "transfers": transfers, "fatal_error": failure,
                                       "results": results}, indent=2) + "\n")
    require(unchanged and failure is None and all(transfers[e] == 1 for e in results), failure or transfers)
    require(all(row["clean_exit"] for row in cleanup.values()), cleanup)
    print(f"Three browsers match {len(EXPECTED)} grid rectangles and {len(COLORS)} pixel/hit points.")


if __name__ == "__main__":
    main()
