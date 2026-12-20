#!/usr/bin/env python3
"""Check native SVG resource pixels and geometry against two browser references."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_animation_frames import rook_tool
from png_capture import capture_png, decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "svg-paint.html"
HITS = {
    (10, 20): "gradient", (72, 24): "clipped", (94, 24): "paint",
    (127, 24): "paint", (135, 24): "clipped", (165, 24): "masked",
    (197, 24): "masked", (30, 88): "outline", (197, 85): "alpha-target",
    (71, 90): "paint", (75, 90): "dashed", (83, 90): "paint", (87, 90): "dashed",
}
SAMPLES = {
    (10, 20): (210, 0, 45, 255), (50, 20): (40, 0, 215, 255),
    (72, 24): (0, 255, 0, 255), (94, 24): (255, 255, 255, 255),
    (127, 24): (255, 255, 255, 255), (135, 24): (0, 255, 0, 255),
    (165, 24): (0, 0, 255, 255), (197, 24): (255, 255, 255, 255),
    (10, 88): (210, 0, 45, 255), (50, 88): (40, 0, 215, 255),
    (165, 85): (0, 255, 0, 255), (197, 85): (255, 255, 255, 255),
    (71, 90): (255, 255, 255, 255), (75, 90): (255, 0, 0, 255),
    (83, 90): (255, 255, 255, 255), (87, 90): (255, 0, 0, 255),
}
GRADIENT_SAMPLES = {(10, 20), (50, 20), (10, 88), (50, 88)}


def capture(browser, width=240, height=120):
    engine = browser.engine
    if engine == "rook":
        def tool(name, session, **params):
            return rook_tool(browser, name, **params)

        frame, data = capture_png(tool, browser.session)
        return data, frame
    clip = dict(x=0, y=0, width=width, height=height)
    if engine == "chrome":
        params = dict(format="png", fromSurface=True, captureBeyondViewport=False, clip=dict(**clip, scale=1))
        reply = browser.client.call("Page.captureScreenshot", params, browser.session)
    else:
        params = dict(context=browser.client.context, origin="viewport",
                      clip=dict(type="box", **clip))
        reply = browser.client.call("browsingContext.captureScreenshot", params)
    return base64.b64decode(reply["data"], validate=True), None


def workflow(browser, png_path):
    hits = json.loads(browser.evaluate(f"""
        JSON.stringify({json.dumps(list(HITS))}.map(([x,y]) => document.elementFromPoint(x,y)?.id))
    """))
    require(hits == list(HITS.values()), (browser.engine, hits))
    data, frame = capture(browser)
    image = decode_png(data, frame, allow_rgb=frame is None, reconstruct=True)
    expected_size = (1280, 720) if frame else (240, 120)
    require((image["width"], image["height"]) == expected_size, (browser.engine, expected_size))
    pixels = {}
    for point, expected in SAMPLES.items():
        x, y = point
        start = (y * image["width"] + x) * 4
        actual = list(image["rgba"][start:start + 4])
        tolerance = 3 if point in GRADIENT_SAMPLES else 0
        require(all(abs(a - b) <= tolerance for a, b in zip(actual, expected)),
                (browser.engine, point, actual, expected))
        pixels[f"{x},{y}"] = actual
    clicked = None
    if frame:
        require(rook_tool(browser, "click_at", frame=frame["frame"], x=72, y=24)["page"]["ok"],
                "Native clipping shape point click failed")
        require(rook_tool(browser, "wait", selector="html[data-action=clipped]", timeout_ms=1000)["condition_met"],
                "Native click did not reach the clipped target")
        clicked = "clipped"
    png_path.write_bytes(data)
    return dict(hits=hits, pixels=pixels, clicked=clicked, correct=True,
                png=dict(path=str(png_path), bytes=len(data), sha256=hashlib.sha256(data).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/svg-paint.json"))
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    fixtures = Fixtures()
    results, cleanup = {}, {}
    error = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                path = args.output.with_name(f"{args.output.stem}-{engine}.png")
                results[engine] = workflow(browser, path)
            finally:
                cleanup[engine] = browser.close()
    except Exception as failure:
        error = repr(failure)
    finally:
        fixtures.close()
    unchanged = pins == inputs(args.rook)
    counts = {engine: fixtures.counts(engine).get("/" + FIXTURE, 0) for engine in cleanup}
    args.output.write_text(json.dumps({
        **pins, "inputs_unchanged": unchanged, "fatal_error": error,
        "scope": "Owned HTTP inline SVG. Interior RGBA samples, clip and mask hits, and one native click.",
        "results": results, "cleanup": cleanup, "complete_transfers": counts,
    }, indent=2) + "\n")
    require(unchanged and error is None, error or "Reference input drift")
    require(all(row["clean_exit"] for row in cleanup.values()) and all(n == 1 for n in counts.values()), cleanup)
    print(f"Rook, Chrome and Firefox matched {len(SAMPLES)} sampled SVG pixels and {len(HITS)} hit targets. Rook clicked its clipped shape.")


if __name__ == "__main__":
    main()
