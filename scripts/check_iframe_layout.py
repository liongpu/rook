#!/usr/bin/env python3
"""Check parent frame geometry, scrolling and native PNG over owned HTTP."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_animation_frames import evaluate_when, rook_tool
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "iframe-layout.html"
ASSET = "/iframe-layout-child.html"
EXPECTED = {
    "default": [[0, 0, 304, 154], [300, 150, 2, 2]],
    "peer": [[304, 114, 70, 40], [70, 40, 0, 0]],
    "port": [[0, 154, 234, 94], [228, 88, 3, 3]],
    "frame": [[7, 301, 116, 30], [110, 24, 3, 3]],
    "css-box": [[0, 248, 90, 30], [80, 20, 5, 5]],
    "hidden": [[0, 0, 0, 0], [0, 0, 0, 0]],
}


def evaluate(browser, expression):
    return json.loads(browser.evaluate(f"JSON.stringify({expression})"))


def geometry(browser):
    return evaluate(browser, """(() => {
      const names = ['default','peer','port','frame','css-box','hidden'];
      return Object.fromEntries(names.map(id => {
        const node = document.getElementById(id);
        const {x, y, width, height} = node.getBoundingClientRect();
        return [id, [[x,y,width,height], [node.clientWidth,node.clientHeight,node.clientLeft,node.clientTop]]];
      }));
    })()""")


def native_click(browser):
    def tool(name, session, **params):
        return rook_tool(browser, name, **params)

    meta, data = capture_png(tool, browser.session)
    image = decode_png(data, meta, reconstruct=True)
    samples = {}
    for point, expected in [((1, 180), [255, 0, 0, 255]), ((8, 202), [0, 0, 255, 255])]:
        x, y = point
        start = (y * image["width"] + x) * 4
        actual = list(image["rgba"][start:start + 4])
        require(actual == expected, (point, actual, expected))
        samples[f"{x},{y}"] = actual
    require(rook_tool(browser, "click_at", frame=meta["frame"], x=20, y=235)["page"]["ok"], "Native point click failed")
    require(rook_tool(browser, "wait", selector="html[data-action=action]", timeout_ms=1500)["condition_met"], "Parent click failed")
    return {"png_samples": samples, "clicked_parent": "action"}


def workflow(browser):
    initial = evaluate_when(browser, "JSON.stringify(frameEntries[0] ?? null)")
    require(initial == [False, 157, 88], (browser.engine, initial))
    boxes = geometry(browser)
    require(boxes == EXPECTED, (browser.engine, boxes))
    changed = evaluate(browser, """(() => {
      const peer = document.getElementById('peer');
      peer.width = '80';
      return [peer.width, peer.getAttribute('width'), peer.getBoundingClientRect().width];
    })()""")
    require(changed == ["80", "80", 80], (browser.engine, changed))
    if browser.engine == "rook":
        snapshot = rook_tool(browser, "snapshot")["page"]["snapshot"]
        ref = next(node["ref"] for node in snapshot["nodes"] if node["attributes"].get("id") == "port")
        require(rook_tool(browser, "scroll", x=0, y=100, ref=ref)["page"]["ok"], "Native scroll failed")
    else:
        browser.evaluate("document.getElementById('port').scrollTop=100")
    visible = evaluate_when(browser, "JSON.stringify(frameEntries[1] ?? null)")
    require(visible == [True, 157, 88], (browser.engine, visible))
    hit = evaluate(browser, "[document.getElementById('frame').getBoundingClientRect().y,document.elementFromPoint(10,205)?.id]")
    require(hit == [201, "frame"], (browser.engine, hit))
    native = None
    if browser.engine == "rook":
        require(evaluate(browser, """['peer','frame'].every(id => {
          const f = document.getElementById(id);
          const target = f.contentWindow;
          try { void target.document; }
          catch (error) {
            return f.contentDocument === null && typeof target.postMessage === 'function' && error.name === 'SecurityError';
          }
          return false;
        })"""), "Iframe message endpoint exposed a child DOM")
        native = native_click(browser)
    return {"geometry": boxes, "width_mutation": changed, "observer": [initial, visible], "hit": hit,
            "native": native, "correct": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/iframe-layout.json"))
    args = parser.parse_args()
    pins = inputs(args.rook)
    fixtures = Fixtures()
    results, cleanup = {}, {}
    error = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin, automatic_frames=False)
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
    counts = {engine: fixtures.counts(engine) for engine in cleanup}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({
        **pins, "inputs_unchanged": unchanged, "fatal_error": error,
        "scope": "Parent geometry, observation, hit and frame-bounded input. Rook leaves child navigables absent.",
        "results": results, "cleanup": cleanup, "complete_transfers": counts,
    }, indent=2) + "\n")
    require(unchanged and error is None, error or "Reference input drift")
    require(all(row["clean_exit"] for row in cleanup.values()), cleanup)
    require(all(count.get("/" + FIXTURE) == 1 for count in counts.values()), counts)
    require(counts["rook"].get(ASSET, 0) == 0 and counts["chrome"].get(ASSET) == counts["firefox"].get(ASSET) == 1, counts)
    print("Three browser frame-layout outputs matched. Rook rendered both borders and clicked the parent control.")


if __name__ == "__main__":
    main()
