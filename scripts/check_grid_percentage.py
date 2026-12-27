#!/usr/bin/env python3
"""Compare intrinsic Grid contributions, rendered pixels and native control input."""
import argparse
import hashlib
import json
from pathlib import Path

from check_animation_frames import rook_tool
from check_svg_paint import capture
from png_capture import decode_png
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/grid-percentage.html"
ASSET = "/images/checker.png"
SHARED = {
    "percent": [186, 186, 186], "explicit-zero-min": [186, 186, 186],
    "calc": [186, 143, 186], "percent-max": [186, 182, 260], "obey-min": [186, 204, 204],
    "border-floor": [186, 82, 82], "textarea": [186, 186, 186], "select": [186, 186, 186],
    "intrinsic-max": [186, 90, 180], "non-replaced": [186, 204, 204],
    "svg-max-percent": [186, 93, 186],
}


def value(browser, expression):
    return json.loads(browser.evaluate("JSON.stringify(" + expression + ")"))


def matches(actual, expected):
    return len(actual) == len(expected) and all(abs(a - b) < 0.032 for a, b in zip(actual, expected))


def sample(browser, dest, point):
    png, frame = capture(browser, width=320, height=530)
    image = decode_png(png, frame, allow_rgb=frame is None, reconstruct=True)
    x, y = point
    offset = (y * image["width"] + x) * 4
    pixel = bytes(image["rgba"][offset:offset + 3]).hex()
    dest.write_bytes(png)
    return dict(pixel=pixel, path=str(dest), sha256=hashlib.sha256(png).hexdigest()), frame


def workflow(browser, row, png):
    row["widths"] = value(browser, """Object.fromEntries(Array.from(document.querySelectorAll('.case'), box =>
        [box.dataset.case, Array.from([box,...box.children], node=>node.getBoundingClientRect().width)]
    ))""")
    y = int(value(browser, """(() => {
        const r = document.getElementById('pct').getBoundingClientRect();
        return r.y + r.height / 2;
    })()"""))
    point = (180, y)
    row["initial_hit"] = value(browser, f"document.elementFromPoint({point[0]}, {point[1]})?.id")
    row["initial_png"], frame = sample(browser, png, point)
    if frame:
        click = rook_tool(browser, "click_at", frame=frame["frame"], x=180, y=y)
        require(click["page"]["ok"], click)
        row["ai_focus"] = browser.evaluate("document.activeElement.id")
        ready = rook_tool(browser, "wait", selector="#pct", timeout_ms=1000)
        require(ready["condition_met"], ready)
        target = next(n for n in ready["page"]["snapshot"]["nodes"] if n["attributes"].get("id") == "pct")
        filled = rook_tool(browser, "fill", ref=target["ref"], value="Native grid filter")
        require(filled["page"]["ok"], filled)
        row["ai_value"] = browser.evaluate("document.getElementById('pct').value")
    row["resized"] = value(browser, f"""(() => {{
        const control = document.getElementById('pct');
        control.parentElement.style.setProperty('width', '148px');
        return [control.getBoundingClientRect().width, document.elementFromPoint(180,{y})?.id];
    }})()""")
    row["resized_png"], _ = sample(browser, png.with_name(png.stem + "-resized.png"), point)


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
            browser = ReferenceBrowser(name, args.rook, fixtures.origin)
            row = results[name] = dict(version=browser.metadata)
            try:
                browser.navigate(fixtures.origin + FIXTURE)
                workflow(browser, row, args.output.with_name(f"{args.output.stem}-{name}.png"))
            except Exception as error:
                errors[name] = repr(error)
            finally:
                cleanup[name] = browser.close()
    finally:
        fixtures.close()
        unchanged = pins == inputs(args.rook)
        transfers = {name: fixtures.counts(name) for name in cleanup}
        args.output.write_text(json.dumps(dict(
            pins=pins, inputs_unchanged=unchanged, results=results, transfers=transfers,
            cleanup=cleanup, errors=errors,
        ), indent=2) + "\n")
    require(unchanged and not errors, errors or "Inputs changed")
    for name, row in results.items():
        widths = row["widths"]
        for case, expected in SHARED.items():
            require(matches(widths[case], expected), (name, case, widths[case], expected))
        require(widths["natural"][1] > 186, (name, widths["natural"]))
        expected = [186, 150, 100] if name == "firefox" else [186, 159, 118]
        require(matches(widths["calc-contribution"], expected), (name, widths["calc-contribution"]))
        expected = [186, 110.4, 82] if name == "firefox" else [186, 112.8, 94]
        require(matches(widths["min-contribution"], expected), (name, widths["min-contribution"]))
        for case in ("transferred-min", "image-transferred-min"):
            # Rook applies the opposite-axis floor in CSS Sizing's working draft.
            expected = [186, 100, 100] if name == "rook" else [186, 0, 0]
            require(matches(widths[case], expected), (name, case, widths[case]))
        require(row["initial_hit"] == "pct" and row["initial_png"]["pixel"] == "d3f4de", (name, row))
        require(row["resized"] == [148, ""] and row["resized_png"]["pixel"] == "ffffff", (name, row))
        if name == "rook":
            require(row["ai_focus"] == "pct" and row["ai_value"] == "Native grid filter", row)
        require(transfers[name].get(FIXTURE) == transfers[name].get(ASSET) == 1, transfers)
        require(cleanup[name]["clean_exit"], cleanup)
    print(f"Three engines match {len(SHARED)} Grid cases, the resized control and the paint/hit boundary.")


if __name__ == "__main__":
    main()
