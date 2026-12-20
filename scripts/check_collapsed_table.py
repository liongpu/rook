#!/usr/bin/env python3
"""Compare shared table edges, cell geometry and mutation over owned HTTP."""
import argparse
import hashlib
import json
from pathlib import Path

from check_animation_frames import rook_tool
from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/collapsed-table.html"
GEOMETRY = {
    "main": [8, 8, 124, 61], "body": [11, 10, 119, 56], "row": [11, 10, 119, 28],
    "a": [11, 10, 59.5, 28], "ink": [14, 12, 12, 8], "b": [70.5, 10, 59.5, 28],
    "c": [11, 38, 59.5, 28], "d": [70.5, 38, 59.5, 28],
    "span": [8, 77, 132, 82], "tall": [10, 79, 64, 52], "high": [74, 79, 64, 26],
    "low": [74, 105, 64, 26], "wide": [10, 131, 128, 26],
    "rtl": [8, 167, 84, 26], "rtl-a": [50, 169, 40, 22], "rtl-b": [10, 169, 40, 22],
    "empty": [8, 201, 84, 16],
}
CLIENT = {
    "a": [3, 2, 53, 24], "b": [4, 2, 54, 23], "c": [3, 2, 57, 23], "d": [0, 3, 58, 22],
    "tall": [2, 2, 58, 47], "high": [3, 2, 59, 22], "low": [4, 2, 58, 21],
    "wide": [2, 3, 124, 21], "rtl-a": [2, 2, 36, 18], "rtl-b": [2, 2, 36, 18],
    "empty": [0, 0, 84, 16],
}
PIXELS = {
    (3, 20): "ffffff", (10, 22): "008000", (18, 15): "000000", (30, 22): "dcffdc",
    (70, 22): "0000ff", (88, 22): "f0f0f0", (131, 22): "ff0000",
    (41, 38): "800080", (93, 38): "008000", (69, 47): "ffffc8", (72, 47): "f0f0f0",
    (41, 67): "000000", (74, 94): "800080", (74, 114): "008000",
    (48, 105): "dcf0ff", (110, 105): "ff0000", (44, 129): "000000",
    (44, 131): "ffffff", (44, 132): "000000", (50, 176): "0000ff", (8, 205): "ffffff",
}


def evaluate(browser, source):
    return json.loads(browser.evaluate(f"JSON.stringify({source})"))


def sample(browser, points, path):
    png, frame = capture(browser, width=170, height=216)
    image = decode_png(png, frame, allow_rgb=frame is None, reconstruct=True)
    colors = {}
    for x, y in points:
        start = (y * image["width"] + x) * 4
        colors[f"{x},{y}"] = bytes(image["rgba"][start:start + 3]).hex()
    path.write_bytes(png)
    return dict(path=str(path), sha256=hashlib.sha256(png).hexdigest(), colors=colors), frame


def expected_pixels(points):
    return {f"{x},{y}": color for (x, y), color in points.items()}


def workflow(browser, row, path):
    boxes = evaluate(browser, f"""Object.fromEntries({json.dumps(list(GEOMETRY))}.map(id => {{
        const e = document.getElementById(id);
        const r = e.getBoundingClientRect();
        return [id,[r.x,r.y,r.width,r.height,e.clientLeft,e.clientTop,e.clientWidth,e.clientHeight]];
    }}))""")
    row["boxes"] = boxes
    row["image"], frame = sample(browser, PIXELS, path)
    row["hit"] = evaluate(browser, "document.elementFromPoint(18,15).id")
    if frame:
        browser.evaluate("""document.getElementById('ink').addEventListener('click', () => {
            document.documentElement.dataset.tableClick = 'yes';
        }); 'armed'""")
        response = rook_tool(browser, "click_at", frame=frame["frame"], x=18, y=15)
        require(response["page"]["ok"], response)
        row["ai_click"] = rook_tool(browser, "wait", selector='html[data-table-click=yes]',
                                    timeout_ms=1000)["condition_met"]
    row["mutated_client_left"] = evaluate(browser, """(() => {
        const cell = document.getElementById('d');
        cell.style.setProperty('border-left', '2px solid orange');
        return cell.clientLeft;
    })()""")
    row["mutated"], _ = sample(browser, [(70, 47)], path.with_name(path.stem + "-mutated.png"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pins = inputs(args.rook)
    fixtures = Fixtures()
    results, cleanup, errors = {}, {}, {}
    try:
        for name in ("rook", "chrome", "firefox"):
            engine = ReferenceBrowser(name, args.rook, fixtures.origin)
            row = results[name] = dict(version=engine.metadata)
            try:
                engine.navigate(fixtures.origin + FIXTURE)
                workflow(engine, row, args.output.with_name(f"{args.output.stem}-{name}.png"))
            except Exception as error:
                errors[name] = repr(error)
            finally:
                cleanup[name] = engine.close()
    finally:
        fixtures.close()
        unchanged = pins == inputs(args.rook)
        transfers = {name: fixtures.counts(name).get(FIXTURE, 0) for name in cleanup}
        args.output.write_text(json.dumps(dict(
            pins=pins, inputs_unchanged=unchanged, results=results, transfers=transfers,
            cleanup=cleanup, errors=errors,
        ), indent=2) + "\n")
    require(unchanged and not errors, errors or "Inputs changed")
    for name, row in results.items():
        require({id: box[:4] for id, box in row["boxes"].items()} == GEOMETRY, (name, row["boxes"]))
        require({id: row["boxes"][id][4:] for id in CLIENT} == CLIENT, (name, row["boxes"]))
        require(row["image"]["colors"] == expected_pixels(PIXELS), (name, row["image"]["colors"]))
        require(row["hit"] == "ink" and (name != "rook" or row["ai_click"]), (name, row["hit"]))
        require(row["mutated_client_left"] == 5 and row["mutated"]["colors"] == {"70,47": "ffa500"},
                (name, row["mutated_client_left"], row["mutated"]))
        require(transfers[name] == 1 and cleanup[name]["clean_exit"], (transfers, cleanup))
    print(f"Three engines agree on {len(GEOMETRY)} boxes, {len(PIXELS)} interior pixels and the updated border.")


if __name__ == "__main__":
    main()
