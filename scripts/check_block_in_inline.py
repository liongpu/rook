#!/usr/bin/env python3
"""Check split normal-flow geometry and native hit and paint over owned HTTP."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_animation_frames import rook_tool
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "block-in-inline.html"
EXPECTED = {
    "host": [0, 0, 200, 58],
    "before": [180, 1, 20, 10],
    "block": [0, 15, 100, 12],
    "second": [0, 35, 100, 12],
    "after": [180, 47, 20, 10],
    "empty-host": [0, 58, 200, 24],
    "only": [0, 63, 100, 12],
    "atomic": [0, 82, 65, 24],
    "fixed": [0, 86, 65, 16],
}


def evaluate(browser, expression):
    return json.loads(browser.evaluate(f"JSON.stringify({expression})"))


def geometry(browser):
    return evaluate(browser, """(() => {
      const rect = ({x, y, width, height}) => [x, y, width, height];
      const b = id => document.getElementById(id);
      const keys = ['host', 'before', 'block', 'second', 'after', 'empty-host', 'only', 'atomic', 'fixed'];
      return {
        blocks: Object.fromEntries(keys.map(id => [id, rect(b(id).getBoundingClientRect())])),
        continuations: Object.fromEntries(['owner', 'nested', 'empty-owner'].map(
          id => [id, Array.from(b(id).getClientRects(), rect)]
        )),
        dom_unchanged: b('block').parentElement === b('nested') && b('nested').parentElement === b('owner'),
        hit: document.elementFromPoint(10, 20)?.id,
      };
    })()""")


def rook_paint_and_click(browser):
    def tool(name, session, **kwargs):
        return rook_tool(browser, name, **kwargs)

    meta, data = capture_png(tool, browser.session)
    png = decode_png(data, meta, reconstruct=True)
    samples = {}
    for point, expected in [((10, 20), [0, 0, 255, 255]), ((110, 20), [255, 255, 255, 255])]:
        x, y = point
        start = (y * png["width"] + x) * 4
        actual = list(png["rgba"][start:start + 4])
        require(actual == expected, (point, actual, expected))
        samples[f"{x},{y}"] = actual
    require(rook_tool(browser, "click_at", frame=meta["frame"], x=10, y=20)["page"]["ok"], "AI point click failed")
    require(rook_tool(browser, "wait", selector="html[data-clicked=block]", timeout_ms=1000)["condition_met"],
            "AI point click did not reach the block")
    return {"png_samples": samples, "native_click_target": "block"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/block-in-inline.json"))
    args = parser.parse_args()
    pins = inputs(args.rook)
    fixtures = Fixtures()
    outputs, cleanup = {}, {}
    native = None
    error = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                row = outputs[engine] = geometry(browser)
                require(row["blocks"] == EXPECTED and row["dom_unchanged"] and row["hit"] == "block", (engine, row))
                if engine == "rook":
                    expected = [
                        [180, 11, 20, 0], [0, 15, 100, 12], [200, 33, 0, 0],
                        [0, 35, 100, 12], [180, 57, 20, 0],
                    ]
                    require(row["continuations"]["owner"] == row["continuations"]["nested"] == expected, row)
                    require(row["continuations"]["empty-owner"] == [
                        [200, 59, 0, 0], [0, 63, 100, 12], [200, 81, 0, 0],
                    ], row)
                    native = rook_paint_and_click(browser)
                row["correct"] = True
            finally:
                cleanup[engine] = browser.close()
    except Exception as failure:
        error = repr(failure)
    finally:
        fixtures.close()
    unchanged = pins == inputs(args.rook)
    counts = {engine: fixtures.counts(engine).get("/" + FIXTURE, 0) for engine in cleanup}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({
        **pins, "inputs_unchanged": unchanged,
        "scope": "Owned HTTP, shared block positions, DOM identity and hit. Inline owner fragments differ by engine.",
        "results": outputs, "native": native, "cleanup": cleanup,
        "complete_transfers": counts, "fatal_error": error,
    }, indent=2) + "\n")
    require(unchanged and error is None, error or "Reference input drift")
    require(all(row["clean_exit"] for row in cleanup.values()) and all(count == 1 for count in counts.values()), cleanup)
    print("Three browsers matched block geometry and hit; Rook rendered PNG pixels and clicked by frame.")


if __name__ == "__main__":
    main()
