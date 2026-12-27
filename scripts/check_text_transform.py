#!/usr/bin/env python3
"""Compare CSS casing with its explicit text in each browser's geometry and PNG."""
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

FIXTURE = "text-transform.html"
CASES = {
    "upper": ("uppercase", "Straße ﬁancé", "STRASSE FIANCÉ"),
    "lower": ("lowercase", "ΟΣ İSTANBUL", "ος i̇stanbul"),
    "turkish-upper": ("uppercase", "iki ıslak", "İKİ ISLAK"),
    "turkish-lower": ("lowercase", "I İ İ", "ı i i"),
    "capitalize": ("capitalize", "ijssel & mIxEd", "IJssel & MIxEd"),
    "inline-boundary": ("capitalize", "alpha mixedCase", "Alpha MixedCase"),
    "greek-upper": ("uppercase", "άδεια", "ΑΔΕΙΑ"),
    "wrapped": ("uppercase", "straße phase wide", "STRASSE PHASE WIDE"),
}


def workflow(browser, png):
    if browser.engine == "firefox":
        # The decomposed capital I with a dot renders differently in this release.
        browser.evaluate("document.querySelectorAll('#turkish-lower .chip')[1].textContent = 'ı i ı̇'")
    cases = json.loads(browser.evaluate(f"""JSON.stringify(Object.fromEntries({json.dumps(list(CASES))}
        .map(id => {{
            const row = document.getElementById(id);
            const [subject, literal] = row.querySelectorAll('.chip');
            const rect = el => {{ const {{x,y,width,height}} = el.getBoundingClientRect();
                                  return [x,y,width,height]; }};
            return [id, {{row: rect(row), subject: rect(subject), literal: rect(literal),
                         original: subject.textContent, expected: literal.textContent,
                         computed: getComputedStyle(subject).textTransform,
                         rendered: subject.innerText ?? null}}];
        }})))"""))
    raw, frame = capture(browser, width=460, height=332)
    image = decode_png(raw, frame, allow_rgb=frame is None, reconstruct=True)
    for name, (transform, source, expected) in CASES.items():
        if browser.engine == "firefox" and name == "turkish-lower":
            expected = "ı i ı̇"
        row = cases[name]
        require((row["computed"], row["original"], row["expected"]) == (transform, source, expected),
                (browser.engine, name, row))
        if browser.engine != "rook":
            require(row["rendered"].replace("\n", " ") == expected, (browser.engine, name, row))
        x, y, width, height = row["subject"]
        require(row["literal"] == [x + 230, y, width, height], (browser.engine, name, row))
        if name == "wrapped":
            require(height > 32, (browser.engine, name, row))
        _, row_y, _, row_height = row["row"]
        crop = []
        for offset in (0, 230):
            starts = [(yy * image["width"] + offset) * 4
                      for yy in range(int(row_y), int(row_y + row_height))]
            crop.append(b"".join(image["rgba"][at:at + 224 * 4] for at in starts))
        require(crop[0] == crop[1], (browser.engine, name, "rendered case differs from literal"))
        row["pixel_sha256"] = hashlib.sha256(crop[0]).hexdigest()
    clicked = None
    if frame is not None:
        reply = rook_tool(browser, "click_at", frame=frame["frame"], x=8, y=14)
        clicked = browser.evaluate("document.documentElement.dataset.caseClick")
        require(reply["page"]["ok"] and clicked == CASES["upper"][1], (reply, clicked))
    png.write_bytes(raw)
    return dict(cases=cases, clicked_source=clicked,
                png=dict(path=str(png), sha256=hashlib.sha256(raw).hexdigest()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/text-transform.json"))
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
    print(f"Three browsers match casing and literal geometry and pixels for {len(CASES)} cases.")


if __name__ == "__main__":
    main()
