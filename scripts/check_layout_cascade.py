#!/usr/bin/env python3
"""Verify the layout timing fixture against Chrome and Firefox, plus fractional flex sizing."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from benchmark_relational_selectors import CASCADE_ROUTE, CASCADE_WORKFLOW, cascade, cascade_expected, fixture
from reference_browser import ReferenceBrowser
from reference_inputs import inputs, require


def cases():
    for extra in (0, 1536):
        yield f"cascade-{3 + extra}", cascade(extra), CASCADE_WORKFLOW, cascade_expected(extra)
    yield ("flex-cell", b"""<!doctype html><style>
        body { margin:0 } main { display:flex; width:160px }
        #left { display:table-cell; width:40px }
        #right { flex:1; min-width:0; line-height:20.1px }
        </style><main><span id=left></span><div id=right>text</div></main>""",
        """JSON.stringify((() => {
          const left=document.querySelector('#left'), right=document.querySelector('#right');
          const r=right.getBoundingClientRect();
          return [getComputedStyle(left).display,r.x,r.width,Math.round(r.height*10),
                  r.height===left.getBoundingClientRect().height];
        })())""", ["block", 40, 120, 201, True])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    report = dict(pins=inputs(args.rook), results=[])
    try:
        for name, body, source, expected in cases():
            requests = []
            with fixture(CASCADE_ROUTE, body, requests) as origin:
                for engine in ("rook", "chrome", "firefox"):
                    row = dict(engine=engine, case=name, expected=expected,
                               fixture_sha256=sha256(body).hexdigest())
                    report["results"].append(row)
                    start = len(requests)
                    browser = ReferenceBrowser(engine, args.rook, origin, capture_snapshot=False)
                    try:
                        browser.navigate(origin + CASCADE_ROUTE)
                        actual = json.loads(browser.evaluate(source))
                        row.update(actual=actual, requests=requests[start:], version=browser.metadata)
                    finally:
                        row["cleanup"] = browser.close()
                    row["correct"] = (actual == expected and row["cleanup"]["clean_exit"]
                                      and row["requests"] == [["GET", CASCADE_ROUTE, 200]])
                    print(name, engine, actual, row["correct"], flush=True)
    finally:
        report["inputs_unchanged"] = report["pins"] == inputs(args.rook)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n")
    require(report["inputs_unchanged"] and all(row["correct"] for row in report["results"]),
            "See layout reference report")


if __name__ == "__main__":
    main()
