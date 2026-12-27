#!/usr/bin/env python3
"""Verify logical selector lists in DOM, CSS, native AI waiting and painted CSS masks."""
import argparse
import hashlib
import json
from pathlib import Path

from check_animation_frames import rook_tool
from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/complex-selectors.html"
MASK = "/complex-selector-mask.svg"
EXPECTED = {
    "lists": ["first", "middle"], "siblings": ["tail"], "empty": [], "strict": True,
    "color": ["rgb(0, 128, 0)", "rgb(0, 0, 255)", "rgb(0, 0, 255)"],
    "content": ['""', '""', "none"], "tail": ["flex", "rgb(200, 200, 200)"],
    "scoped": [[], ["inside"], "rgb(0, 0, 255)", "rgb(230, 230, 230)"],
}
AFTER = {
    **EXPECTED, "lists": ["first"], "siblings": [],
    "color": ["rgb(0, 0, 255)", "rgb(0, 128, 0)", "rgb(0, 0, 255)"],
    "content": ["none", '""', '""'],
}
ASSET = Path(__file__).resolve().parents[1] / "benchmarks" / "fixtures" / MASK[1:]
RED = [255, 0, 0, 255]
GRAY = [230, 230, 230, 255]
POINTS = {4: RED, 14: GRAY, 34: RED, 44: GRAY, 64: [200, 200, 200, 255]}


def workflow(browser, row, png):
    row["before"] = json.loads(browser.evaluate("JSON.stringify(selectorState())"))
    rgb, frame = capture(browser, width=92, height=18)
    png.write_bytes(rgb)
    row["png"] = dict(path=str(png), sha256=hashlib.sha256(rgb).hexdigest())
    image = decode_png(rgb, frame, allow_rgb=frame is None, reconstruct=True)
    row["pixels"] = {}
    for x in POINTS:
        offset = (8 * image["width"] + x) * 4
        row["pixels"][x] = list(image["rgba"][offset:offset + 4])
    if browser.engine == "rook":
        response = rook_tool(browser, "wait", selector=":is(#first + #middle):not(:last-child)", timeout_ms=1000)
        row["ai_wait"] = response["condition_met"]
    row["after"] = json.loads(browser.evaluate("""
        document.querySelector(".breadcrumbs").append(document.getElementById("first"));
        JSON.stringify(selectorState())
    """))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    mask_sha256 = hashlib.sha256(ASSET.read_bytes()).hexdigest()
    results, cleanup, transfers, errors = {}, {}, {}, {}
    fixtures = Fixtures()
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            row = results[engine] = dict(version=browser.metadata)
            try:
                browser.navigate(fixtures.origin + FIXTURE)
                png = args.output.with_name(f"{args.output.stem}-{engine}.png")
                workflow(browser, row, png)
            except Exception as failure:
                errors[engine] = repr(failure)
            finally:
                cleanup[engine] = browser.close()
                transfers[engine] = fixtures.counts(engine)
    finally:
        fixtures.close()
        unchanged = pins == inputs(args.rook) and mask_sha256 == hashlib.sha256(ASSET.read_bytes()).hexdigest()
        args.output.write_text(json.dumps(dict(pins=pins, mask_sha256=mask_sha256,
                                              inputs_unchanged=unchanged, results=results,
                                              transfers=transfers, errors=errors, cleanup=cleanup), indent=2) + "\n")
    require(not errors and unchanged, errors or "Reference inputs changed")
    for engine, row in results.items():
        require(row["before"] == EXPECTED, (engine, row["before"]))
        require(row["pixels"] == POINTS, (engine, row["pixels"]))
        require(row["after"] == AFTER, (engine, row["after"]))
        require(engine != "rook" or row["ai_wait"], "Native AI wait failed")
        require(transfers[engine].get(FIXTURE) == 1 and transfers[engine].get(MASK, 0) >= 1, transfers)
        require(cleanup[engine]["clean_exit"], cleanup)
    print("Logical selector lists matched the expected DOM, cascade, SVG mask pixels and live updates.")


if __name__ == "__main__":
    main()
