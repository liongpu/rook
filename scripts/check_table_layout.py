#!/usr/bin/env python3
"""Compare owned HTTP table layouts and exercise native scrolling and point input."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_animation_frames import evaluate_when, rook_tool
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "table-layout.html"
EXPECTED = {
    "fixed": [0, 0, 240, 68], "caption": [0, 0, 240, 12], "fixed-group": [7, 18, 226, 44],
    "first-row": [7, 18, 226, 20], "second-row": [7, 42, 226, 20], "tall": [7, 18, 45, 44],
    "first-line": [57, 18, 70, 20], "remaining": [132, 18, 101, 20], "wide": [57, 42, 176, 20],
    "automatic": [0, 68, 102, 32], "auto-body": [4, 72, 94, 10], "auto-a": [4, 72, 30, 10],
    "auto-b": [38, 72, 60, 10], "footer": [4, 86, 94, 10], "auto-wide": [4, 86, 94, 10],
    "port": [0, 100, 192, 82], "watched": [6, 221, 140, 24], "target": [6, 221, 70, 24],
    "go": [6, 224, 35, 18],
}


def evaluate(browser, expression):
    return json.loads(browser.evaluate(f"JSON.stringify({expression})"))


def geometry(browser):
    return evaluate(browser, f"""Object.fromEntries({json.dumps(list(EXPECTED))}.map(id => {{
        const {{x,y,width,height}} = document.getElementById(id).getBoundingClientRect();
        return [id, [x,y,width,height]];
    }}))""")


def native_click(browser):
    def tool(name, session, **params):
        return rook_tool(browser, name, **params)

    meta, data = capture_png(tool, browser.session)
    image = decode_png(data, meta, reconstruct=True)
    samples = {}
    for point, expected in [((64, 163), [0, 0, 255, 255]), ((10, 150), [0, 128, 0, 255])]:
        x, y = point
        start = (y * image["width"] + x) * 4
        actual = list(image["rgba"][start:start + 4])
        require(actual == expected, (point, actual, expected))
        samples[f"{x},{y}"] = actual
    require(rook_tool(browser, "click_at", frame=meta["frame"], x=10, y=150)["page"]["ok"], "Native point click failed")
    require(rook_tool(browser, "wait", selector="html[data-action=go]", timeout_ms=1500)["condition_met"],
            "The button in the table did not receive the click")
    return {"png_samples": samples, "clicked": "go"}


def workflow(browser):
    initial = evaluate_when(browser, "JSON.stringify(entries[0] ?? null)")
    require(initial == [False, 76, 24], (browser.engine, initial))
    boxes = geometry(browser)
    require(boxes == EXPECTED, (browser.engine, boxes))
    caption_boxes = evaluate(browser, """(() => {
      const table = document.getElementById('fixed');
      return {client: [table.clientWidth,table.clientHeight,table.clientLeft,table.clientTop],
              rects: Array.from(table.getClientRects(), ({x,y,width,height}) => [x,y,width,height])};
    })()""")
    require(caption_boxes["client"][:2] == [240, 68], (browser.engine, caption_boxes))
    if browser.engine == "rook":
        snapshot = rook_tool(browser, "snapshot")["page"]["snapshot"]
        ref = next(node["ref"] for node in snapshot["nodes"] if node["attributes"].get("id") == "port")
        require(rook_tool(browser, "scroll", x=0, y=80, ref=ref)["page"]["ok"], "Native scroll failed")
    else:
        browser.evaluate("document.getElementById('port').scrollTop=80")
    visible = evaluate_when(browser, "JSON.stringify(entries[1] ?? null)")
    require(visible == [True, 76, 24], (browser.engine, visible))
    hit = evaluate(browser, "[document.getElementById('target').getBoundingClientRect().y,document.elementFromPoint(64,163)?.id]")
    require(hit == [141, "target"], (browser.engine, hit))
    native = native_click(browser) if browser.engine == "rook" else None
    changed = evaluate(browser, """(() => {
      const cell = document.getElementById('tall');
      cell.setAttribute('rowspan', '1');
      const wide = document.getElementById('wide');
      return [cell.getBoundingClientRect().height, wide.getBoundingClientRect().x, wide.getBoundingClientRect().width];
    })()""")
    require(changed == [20, 7, 120], (browser.engine, changed))
    return {"geometry": boxes, "caption_geometry": caption_boxes, "span_mutation": changed,
            "observer": [initial, visible], "hit": hit, "native": native, "correct": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/table-layout.json"))
    args = parser.parse_args()
    pins = inputs(args.rook)
    fixtures = Fixtures()
    results, cleanup = {}, {}
    error = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                results[engine] = workflow(browser)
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
        **pins, "inputs_unchanged": unchanged, "fatal_error": error,
        "scope": "Owned HTTP and common table layout, client size, observed cell and hit. Caption fragments are recorded per engine.",
        "results": results, "cleanup": cleanup, "complete_transfers": counts,
    }, indent=2) + "\n")
    require(unchanged and error is None, error or "Reference input drift")
    require(all(row["clean_exit"] for row in cleanup.values()) and all(n == 1 for n in counts.values()), cleanup)
    print("Three browsers matched table geometry, mutation, observer and hit. Rook rendered PNG pixels and clicked the cell's button.")


if __name__ == "__main__":
    main()
