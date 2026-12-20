#!/usr/bin/env python3
"""Compare native fragmented inline geometry, paint and point activation."""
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

FIXTURE = "inline-decoration.html"
EXPECTED = {
    "single": [[5, 6, 42, 12]],
    "after": [[52, 12, 26, 0]],
    "wrap": [[5, 38, 34, 12], [0, 62, 34, 12]],
    "first": [[13, 44, 26, 0]],
    "last": [[0, 68, 26, 0]],
    "rtl": [[147, 94, 48, 12]],
    "rtl-atom": [[161, 100, 26, 0]],
    "intrinsic": [[0, 120, 78, 24]],
    "nested": [[5, 126, 42, 12]],
    "negative": [[18, 158, 83, 12]],
    "percent": [[29, 163, 66, 2]],
    "negative-next": [[97, 164, 26, 0]],
    "empty": [[31, 191, 12, 10]],
    "empty-next": [[48, 196, 26, 0]],
    "forced": [[5, 222, 34, 12], [0, 246, 34, 12]],
    "interrupt": [[0, 296, 52, 12]],
}
RED = [229, 51, 64, 255]
BLUE = [103, 169, 245, 255]
GREEN = [19, 161, 90, 255]
WHITE = [255, 255, 255, 255]
POINTS = {
    (4, 12): ("single-host", WHITE),
    (5, 12): ("single", RED),
    (9, 12): ("single", BLUE),
    (46, 12): ("single", RED),
    (47, 12): ("single-host", WHITE),
    (5, 44): ("wrap", RED),
    (37, 44): ("wrap", BLUE),
    (0, 68): ("wrap", BLUE),
    (33, 68): ("wrap", RED),
    (150, 100): ("rtl", BLUE),
    (193, 100): ("rtl", RED),
    (194, 104): ("rtl", RED),
    (196, 100): ("rtl-host", WHITE),
    (31, 196): ("empty", RED),
    (36, 196): ("empty", BLUE),
    (43, 196): ("empty-host", WHITE),
    (35, 228): ("forced", BLUE),
    (0, 252): ("forced", BLUE),
    (50, 300): ("interrupt", GREEN),
}
INTERRUPTION_POINT = (53, 300)


def workflow(browser, png):
    names = [*EXPECTED, "interrupted"]
    geometry = json.loads(browser.evaluate(f"""JSON.stringify(Object.fromEntries(
        {json.dumps(names)}.map(id => [id, [...document.getElementById(id).getClientRects()]
          .map(({{x,y,width,height}}) => [x,y,width,height])])))"""))
    for name, expected in EXPECTED.items():
        require(geometry[name] == expected, (browser.engine, name, geometry[name], expected))
    # Chrome includes the anonymous block's containing width in the owner's CSSOM list.
    block_width = 200 if browser.engine == "chrome" else 52
    require(geometry["interrupted"] == [[5, 278, 34, 12], [0, 296, block_width, 12], [0, 314, 34, 12]],
            (browser.engine, geometry["interrupted"]))
    raw, frame = capture(browser, width=220, height=360)
    image = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
    points_expected = {**POINTS, INTERRUPTION_POINT: (
        "interrupted-host" if browser.engine == "rook" else "interrupted", WHITE)}
    targets = json.loads(browser.evaluate(f"JSON.stringify({json.dumps(list(points_expected))}.map("
                                          "([x,y]) => document.elementFromPoint(x,y)?.id))"))
    points = []
    for ((x, y), (name, rgba)), hit in zip(points_expected.items(), targets, strict=True):
        at = (y * image["width"] + x) * 4
        actual = list(image["rgba"][at:at + 4])
        require(hit == name and actual == rgba, (browser.engine, x, y, name, rgba, hit, actual))
        points.append(dict(x=x, y=y, hit=hit, rgba=actual))
    clicked = None
    if frame:
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=5, y=12)
        require(reply["page"]["ok"], "Inline border point click failed")
        clicked = browser.evaluate("document.documentElement.dataset.inlineClick")
        require(clicked == "single", clicked)
    png.write_bytes(raw)
    return dict(geometry=geometry, points=points, clicked=clicked,
                png=dict(path=str(png), sha256=hashlib.sha256(raw).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/inline-decoration.json"))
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
    print(f"Three browsers match {sum(map(len, EXPECTED.values()))} inline rectangles and {len(POINTS)} paint/hit points.")


if __name__ == "__main__":
    main()
