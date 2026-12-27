#!/usr/bin/env python3
"""Check the same declarative-shadow fixture in Rook, Chrome and Firefox."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "declarative-shadow.html"
PROBE = """JSON.stringify((() => {
    const el = id => document.getElementById(id);
    const box = id => {
        const {x,y,width,height} = el(id).getBoundingClientRect();
        return [x,y,width,height];
    };
    return {
        trigger: box("trigger"), panel: box("panel"), after: box("after"),
        unassigned: box("unassigned"),
        privateHit: document.elementFromPoint(2, 2)?.id,
        panelHit: document.elementFromPoint(2, 40)?.id,
        active: document.activeElement.id,
        templates: document.querySelectorAll("#host template").length,
        privateNodes: document.querySelectorAll("#private").length,
        inert: el("fragment").querySelectorAll("template").length,
    };
})())"""
EXPECTED_CLOSED = {
    "trigger": [0, 12, 80, 24], "panel": [0, 0, 0, 0], "after": [0, 36, 80, 20],
    "unassigned": [0, 0, 0, 0], "privateHit": "host", "panelHit": "after",
    "active": "", "templates": 0, "privateNodes": 0, "inert": 1,
}
EXPECTED_OPEN = dict(EXPECTED_CLOSED, panel=[0, 36, 80, 20], after=[0, 56, 80, 20],
                     panelHit="panel")


def screenshot(browser):
    if browser.engine == "rook":
        return capture(browser, width=1280, height=720)
    if browser.engine == "chrome":
        data = browser.client.call("Page.captureScreenshot", {"format": "png"}, browser.session)
    else:
        data = browser.client.call("browsingContext.captureScreenshot", {
            "context": browser.client.context,
        })
    return base64.b64decode(data["data"], validate=True), None


def workflow(browser, directory):
    browser.evaluate("""document.getElementById("fragment").innerHTML =
        '<template shadowrootmode="open"><p>Inert inside a fragment</p></template>'""")
    stages = {}
    for stage, action, expected in (
        ("initial", None, EXPECTED_CLOSED),
        ("focused", 'document.getElementById("trigger").focus()', dict(EXPECTED_OPEN, active="trigger")),
        ("blurred", 'document.activeElement.blur()', EXPECTED_CLOSED),
        ("loaded", 'document.getElementById("host").setAttribute("loaded", "")', EXPECTED_OPEN),
        ("unloaded", 'document.getElementById("host").removeAttribute("loaded")', EXPECTED_CLOSED),
    ):
        if action:
            browser.evaluate(action)
        geometry = json.loads(browser.evaluate(PROBE))
        # Gecko's observed focus invalidation differs on the pinned build. Keep
        # the geometry and the focused light DOM button in the comparison.
        focus_difference = (browser.engine == "firefox" and stage == "focused"
                            and geometry == dict(EXPECTED_CLOSED, active="trigger"))
        require(geometry == expected or focus_difference, (browser.engine, stage, geometry, expected))
        raw, frame = screenshot(browser)
        decoded = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
        pixels = []
        panel_color = [225, 43, 56, 255] if geometry["panelHit"] == "panel" else [31, 94, 170, 255]
        for x, y, color in ((2, 2, [22, 140, 79, 255]), (2, 40, panel_color)):
            at = (y * decoded["width"] + x) * 4
            rgba = list(decoded["rgba"][at:at + 4])
            require(rgba == color, (browser.engine, stage, x, y, rgba, color))
            pixels.append({"x": x, "y": y, "rgba": rgba})
        path = directory / f"{browser.engine}-shadow-{stage}.png"
        path.write_bytes(raw)
        stages[stage] = dict(geometry=geometry, pixels=pixels, image=str(path),
                             firefox_focus_difference=focus_difference,
                             sha256=hashlib.sha256(raw).hexdigest())
    return stages


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    fixtures = Fixtures()
    engines = {}
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                engines[engine] = dict(build=browser.metadata, stages=workflow(browser, args.output.parent))
                require(fixtures.counts(engine).get(f"/{FIXTURE}") == 1, fixtures.requests)
            finally:
                cleanup = browser.close()
                if engine in engines:
                    engines[engine]["cleanup"] = cleanup
    finally:
        fixtures.close()
    args.output.write_text(json.dumps(dict(pins=pins, engines=engines), indent=2) + "\n")
    print("Five stages checked for Rook, Chrome and Firefox, including any recorded Gecko focus difference")


if __name__ == "__main__":
    main()
