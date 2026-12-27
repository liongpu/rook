#!/usr/bin/env python3
"""Compare CSS variable inheritance, cycles, paint and activation on one HTTP fixture."""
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

FIXTURE = "css-custom-properties.html"
PROPERTIES = {
    "width": "42px", "height": "26px", "--Size": "42px", "--size": "",
    "--v000": "", "--v320": "56px", "--a": "", "--b": "",
    "--after-cycle": "#245cca", "background-color": "rgb(19, 161, 90)",
}
RECTS = {"target": [0, 0, 42, 26], "fallback": [0, 26, 20, 18]}
POINTS = {(40, 14): ("target", [19, 161, 90, 255]),
          (12, 35): ("fallback", [36, 92, 202, 255]),
          (44, 14): ("host", [255, 255, 255, 255])}


def workflow(browser, png):
    result = json.loads(browser.evaluate(f"""JSON.stringify((() => {{
        const target = document.getElementById('target');
        const css = getComputedStyle(target);
        const properties = Object.fromEntries({json.dumps(list(PROPERTIES))}
            .map(p => [p, css.getPropertyValue(p)]));
        const rects = Object.fromEntries(['target','fallback'].map(id => {{
            const {{x,y,width,height}} = document.getElementById(id).getBoundingClientRect();
            return [id, [x,y,width,height]];
        }}));
        const hits = {json.dumps(list(POINTS))}.map(([x,y]) => document.elementFromPoint(x,y).id);
        return {{properties, rects, hits, branchingCycle: css.getPropertyValue('--c')}};
    }})())"""))
    require(result["properties"] == PROPERTIES, (browser.engine, result["properties"]))
    require(result["rects"] == RECTS, (browser.engine, result["rects"]))
    # The pinned Chrome build takes the fallback for --c, which also belongs to the cycle.
    cycle = "#5247a1" if browser.engine == "chrome" else ""
    require(result["branchingCycle"] == cycle, (browser.engine, result["branchingCycle"]))
    raw, frame = capture(browser, width=80, height=54)
    decoded = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
    points = []
    for ((x, y), (name, rgba)), hit in zip(POINTS.items(), result.pop("hits"), strict=True):
        offset = (y * decoded["width"] + x) * 4
        actual = list(decoded["rgba"][offset:offset + 4])
        require(hit == name and actual == rgba, (browser.engine, x, y, name, rgba, hit, actual))
        points.append(dict(x=x, y=y, hit=hit, rgba=actual))
    clicked = None
    if frame is not None:
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=40, y=14)
        require(reply["page"]["ok"], "Native click on the variable-sized box failed")
        clicked = browser.evaluate("document.documentElement.dataset.variableClick")
        require(clicked == "target", clicked)
    result["after_mutation"] = json.loads(browser.evaluate("""JSON.stringify((() => {
        const target = document.getElementById('target');
        const css = getComputedStyle(target);
        document.getElementById('host').style.setProperty('--Size', '61px');
        return [css.width, target.getBoundingClientRect().width];
    })())"""))
    require(result["after_mutation"] == ["61px", 61], (browser.engine, result["after_mutation"]))
    png.write_bytes(raw)
    return {**result, "points": points, "clicked": clicked,
            "png": {"path": str(png), "sha256": hashlib.sha256(raw).hexdigest()}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/css-custom-properties.json"))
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
    print("Three browsers match computed variables, rectangles, paint and hit targets.")


if __name__ == "__main__":
    main()
