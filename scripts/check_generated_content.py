#!/usr/bin/env python3
"""Compare generated content CSSOM, geometry, hit testing and paint over owned HTTP."""
import argparse
import hashlib
import json
from pathlib import Path

from check_animation_frames import rook_tool
from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "generated-content.html"
RED = [229, 51, 64, 255]
BLUE = [103, 169, 245, 255]
GREEN = [19, 161, 90, 255]
WHITE = [255, 255, 255, 255]
POINTS = {
    (5, 8): RED, (25, 8): GREEN, (60, 8): BLUE, (95, 8): WHITE,
    (108, 32): GREEN, (8, 56): BLUE, (32, 56): RED,
    (8, 104): RED, (24, 104): GREEN, (52, 104): BLUE,
    (38, 126): RED, (58, 126): BLUE, (38, 152): RED, (38, 177): RED,
}
EXPECTED = {
    "flex": [20, 0, 36, 20], "grid": [24, 48, 38, 20],
    "textAdvances": True, "dom": ["Core", 1, 0, None],
    "content": ['"A" "x" " "', '"!"', "rgb(50, 60, 70)"],
    "suppression": "none", "overflowHit": "point", "closedHit": "closed",
    "staticSibling": [32, 120, 32, 16], "nativeSibling": [32, 144, 32, 16],
    "nativeStatic": [32, 144, 20, 12], "staticHit": ["inline-dot", "static-native"],
    "inlineContaining": [32, 182, 46, 4], "inlineChild": [34, 174, 21, 8],
    "inlineChildHit": "inline-child",
}
MUTATED = {
    **EXPECTED, "flex": [0, 0, 36, 20],
    "content": ['"A" "yz" " "', '"♪"', "rgb(19, 161, 90)"],
    "overflowHit": "",
}


def workflow(browser, png):
    initial = json.loads(browser.evaluate("JSON.stringify(state())"))
    expected = EXPECTED
    mutated = MUTATED
    if browser.engine == "chrome":
        # Chromium serializes adjacent generated strings as one string.
        expected = {**EXPECTED, "content": ['"Ax "', '"!"', "rgb(50, 60, 70)"]}
        mutated = {**MUTATED, "content": ['"Ayz "', '"♪"', "rgb(19, 161, 90)"]}
    require(initial == expected, (browser.engine, initial))
    raw, frame = capture(browser, width=180, height=200)
    image = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
    pixels = {}
    for (x, y), expected in POINTS.items():
        at = (y * image["width"] + x) * 4
        rgba = list(image["rgba"][at:at + 4])
        require(rgba == expected, (browser.engine, x, y, rgba, expected))
        pixels[f"{x},{y}"] = rgba
    clicked = None
    if frame:
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=108, y=32)
        require(reply["page"]["ok"], reply)
        clicked = browser.evaluate("document.documentElement.dataset.generatedClick")
        require(clicked == "point", clicked)
    browser.evaluate("mutatePage(); 'ok'")
    changed = json.loads(browser.evaluate("JSON.stringify(state())"))
    require(changed == mutated, (browser.engine, changed))
    png.write_bytes(raw)
    return dict(initial=initial, changed=changed, pixels=pixels, clicked=clicked,
                png=dict(path=str(png), sha256=hashlib.sha256(raw).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    fixtures = Fixtures()
    results, cleanup = {}, {}
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            results[engine] = dict(version=browser.metadata)
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                png = args.output.with_name(f"{args.output.stem}-{engine}.png")
                results[engine].update(workflow(browser, png))
            finally:
                cleanup[engine] = browser.close()
    finally:
        fixtures.close()
        unchanged = pins == inputs(args.rook)
        counts = {engine: fixtures.counts(engine).get("/" + FIXTURE, 0) for engine in cleanup}
        args.output.write_text(json.dumps(dict(pins=pins, inputs_unchanged=unchanged, results=results,
                                              transfers=counts, cleanup=cleanup), indent=2) + "\n")
    require(unchanged and all(count == 1 for count in counts.values()), counts)
    require(len(cleanup) == 3 and all(row["clean_exit"] for row in cleanup.values()), cleanup)
    print("Rook, Chrome and Firefox match generated CSSOM, geometry, retargeting and fourteen PNG samples.")


if __name__ == "__main__":
    main()
