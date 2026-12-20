#!/usr/bin/env python3
"""Verify generated list markers, list geometry and native point activation."""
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

FIXTURE = "list-markers.html"
ITEMS = {
    "first": ("decimal", "outside", "Five"),
    "set": ("decimal", "outside", "Eight"),
    "next": ("decimal", "outside", "Nine"),
    "descending": ("decimal", "inside", "Two"),
    "one": ("decimal", "inside", "One"),
    "roman": ("upper-roman", "outside", "Four"),
    "disc": ("disc", "outside", "Disc"),
    "circle": ("circle", "outside", "Circle"),
    "square": ("square", "outside", "Square"),
    "plain": ("none", "outside", "Plain"),
}


def marker_pixels(image, row, left, right):
    ink = []
    for y in range(row, row + 30):
        for x in range(left, right):
            start = (y * image["width"] + x) * 4
            red, green, blue, _ = image["rgba"][start:start + 4]
            if blue - max(red, green) >= 48:
                ink.append((x, y))
    return ink


def workflow(browser, png_path):
    geometry = json.loads(browser.evaluate(f"""JSON.stringify(Object.fromEntries(
        {json.dumps(list(ITEMS))}.map(id => {{
          const li = document.getElementById(id);
          const {{x, y, width, height}} = li.getBoundingClientRect();
          const style = getComputedStyle(li);
          return [id, {{rect:[x,y,width,height], contentX:li.firstElementChild.getBoundingClientRect().x,
                        text:li.textContent, kind:style.listStyleType, position:style.listStylePosition}}];
        }})))"""))
    data, frame = capture(browser, width=330, height=320)
    image = decode_png(data, frame, allow_rgb=frame is None, reconstruct=True)
    require((image["width"], image["height"]) == ((1280, 720) if frame else (330, 320)),
            (browser.engine, "capture size"))
    points = {}
    for index, (node, (kind, position, text)) in enumerate(ITEMS.items()):
        entry = geometry[node]
        y = index * 30
        require(entry["rect"] == [60, y, 240, 30], (browser.engine, node, entry))
        require((entry["kind"], entry["position"], entry["text"]) == (kind, position, text),
                (browser.engine, node, entry))
        if position == "inside":
            require(68 < entry["contentX"] < 90, (browser.engine, node, entry))
            pixels = marker_pixels(image, y, 60, int(entry["contentX"]))
        else:
            require(entry["contentX"] == 60, (browser.engine, node, entry))
            pixels = marker_pixels(image, y, 20, 60)
        require((len(pixels) >= 4) if kind != "none" else not pixels,
                (browser.engine, node, "marker ink", pixels))
        points[node] = pixels
    clicked = None
    if frame:
        for node, solid in (("disc", True), ("circle", False), ("square", True)):
            xs, ys = zip(*points[node])
            core = ((min(xs) + max(xs)) // 2, (min(ys) + max(ys)) // 2)
            require((core in points[node]) == solid, (node, "marker core", points[node]))
        x, y = points["first"][len(points["first"]) // 2]
        require(rook_tool(browser, "click_at", frame=frame["frame"], x=x, y=y)["page"]["ok"],
                "The native marker did not accept a point click")
        clicked = browser.evaluate("document.documentElement.dataset.markerClick")
        require(clicked == "first", "The native marker click did not reach its owning item")
        require(browser.evaluate("CSS.supports('list-style-image', 'url(/forbidden-marker.png)')") == "false",
                "The unsupported marker image was accepted")
        require(browser.evaluate("""(() => {
            const item = document.getElementById('first');
            item.style.setProperty('list-style-image', 'url(/forbidden-marker.png)');
            return getComputedStyle(item).listStyleImage;
        })()""") == "none", "An unsupported image changed the marker")
    png_path.write_bytes(data)
    return dict(geometry=geometry, ink={node: len(pixels) for node, pixels in points.items()},
                clicked=clicked, correct=True,
                png=dict(path=str(png_path), bytes=len(data), sha256=hashlib.sha256(data).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/list-markers.json"))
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
    marker_image_requests = [record for record in fixtures.requests if record["path"] == "/forbidden-marker.png"]
    args.output.write_text(json.dumps({
        **pins, "inputs_unchanged": unchanged, "fatal_error": error,
        "scope": "Owned HTTP list boxes, marker CSS, marker ink and native outside-marker click.",
        "results": results, "cleanup": cleanup, "complete_transfers": counts,
        "marker_image_requests": marker_image_requests,
    }, indent=2) + "\n")
    require(unchanged and error is None, error or "Reference input drift")
    require(not marker_image_requests, "The marker image attempted network access")
    require(all(row["clean_exit"] for row in cleanup.values()) and all(n == 1 for n in counts.values()), cleanup)
    print(f"Rook, Chrome and Firefox matched list geometry, marker CSS and marker visibility for {len(ITEMS)} items.")


if __name__ == "__main__":
    main()
