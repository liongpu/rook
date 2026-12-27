#!/usr/bin/env python3
"""Compare attribute selectors in DOM and CSS and exercise native AI tools."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/attribute-selectors.html"
QUERIES = {
    '[DATA-TESTID]': ['checkout'],
    '[data-testid=checkout-primary]': ['checkout'],
    '[data-testid^="checkout-"][data-testid$="-primary"]': ['checkout'],
    '[data-tags~="two" I]': ['checkout'],
    '[data-tags~="three"]': ['checkout'],
    '[data-tags~="TWO three"]': [],
    '[data-locale|="en"]': ['checkout'],
    '[data-locale|="e"]': [],
    '[data-overlap*="aaaba" i]': ['checkout'],
    '[data-accent="é" i]': [],
    '[type="SUBMIT"]': ['checkout'],
    '[data-empty=""]': ['checkout'],
    '[data-empty^=""], [data-empty$=""], [data-empty*=""]': [],
    '[data-empty|=""]': ['checkout'],
    '[*|href="#checkout"]': ['foreign'],
    '[href], [|href]': [],
    r'[data-\65 scaped="a\]\"b"]': ['checkout'],
    '[data-testid ^ = "checkout-"]': 'invalid',
    '[data-testid=123]': 'invalid',
    '[type=submit q]': 'invalid',
}
EXPLICIT_CASE = ['[type="SUBMIT" s]', '[type="submit" s]']
CASE_SUPPORTED = [[], ['checkout', 'foreign']]
CASE_UNSUPPORTED = ['invalid', 'invalid']
SCRIPT = """
JSON.stringify({ queries: QUERIES.map(selector => {
  try { return Array.from(document.querySelectorAll(selector), el => el.id); }
  catch (error) { return 'invalid'; }
}), color: getComputedStyle(document.getElementById('checkout')).color })
"""
WAIT_SELECTOR = '[data-testid^="checkout-"][data-state*="ready" i]'


def inspect(browser):
    selectors = list(QUERIES) + EXPLICIT_CASE + [WAIT_SELECTOR]
    result = json.loads(browser.evaluate(SCRIPT.replace("QUERIES", json.dumps(selectors))))
    return {"queries": dict(zip(selectors, result["queries"], strict=True)), "color": result["color"]}


def workflow(browser, row, baseline=False):
    row["before"] = inspect(browser)
    row["ai"] = {}
    if browser.engine == "rook" and not baseline:
        row["ai"]["before"] = browser.rook_page_call(
            "rook_wait", selector=WAIT_SELECTOR, timeout_ms=0,
        )["condition_met"]
    browser.evaluate("document.getElementById('checkout').setAttribute('data-state', 'now-Ready'); true")
    row["after"] = inspect(browser)
    if browser.engine == "rook" and not baseline:
        row["ai"]["after"] = browser.rook_page_call(
            "rook_wait", selector=WAIT_SELECTOR, timeout_ms=0,
        )["condition_met"]
        extract = browser.rook_page_call("rook_extract", selector=WAIT_SELECTOR)
        row["ai"]["text"] = [value.strip() for value in json.loads(extract["page"]["result"])]


def verify(engine, row):
    if engine == "baseline":
        require(row["after"]["queries"][WAIT_SELECTOR] == "invalid", row["after"])
        require(row["after"]["color"] == "rgb(0, 0, 255)", row["after"])
        return
    for phase, color, result in (
        ("before", "rgb(0, 0, 255)", []), ("after", "rgb(0, 128, 0)", ["checkout"]),
    ):
        response = row[phase]
        require(response["color"] == color, (engine, phase, response["color"]))
        for selector, expected in {**QUERIES, WAIT_SELECTOR: result}.items():
            actual = response["queries"][selector]
            require(actual == expected, (engine, phase, selector, expected, actual))
        explicit_case = [response["queries"][selector] for selector in EXPLICIT_CASE]
        supported = (CASE_SUPPORTED,) if engine == "rook" else (CASE_SUPPORTED, CASE_UNSUPPORTED)
        require(explicit_case in supported, (engine, phase, EXPLICIT_CASE, explicit_case))
    if engine == "rook":
        require(row["ai"] == {"before": False, "after": True, "text": ["Confirm order"]}, row["ai"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    engines = {"rook": args.rook, "chrome": args.rook, "firefox": args.rook}
    if args.baseline:
        engines["baseline"] = args.baseline
    pins = inputs(args.rook)
    baseline_pins = inputs(args.baseline) if args.baseline else None
    report = {"pins": pins, "baseline_pins": baseline_pins, "results": {}, "errors": {}}
    for name, binary in engines.items():
        fixtures = Fixtures()
        browser = None
        row = report["results"][name] = {}
        engine = "rook" if name == "baseline" else name
        try:
            browser = ReferenceBrowser(engine, binary, fixtures.origin)
            row["version"] = browser.metadata
            browser.navigate(fixtures.origin + FIXTURE)
            workflow(browser, row, baseline=name == "baseline")
            verify(name, row)
            row["completed_transfers"] = fixtures.counts(engine).get(FIXTURE, 0)
            require(row["completed_transfers"] == 1, row)
        except Exception as error:
            report["errors"][name] = repr(error)
        finally:
            try:
                if browser is not None:
                    row["cleanup"] = browser.close()
                    require(row["cleanup"]["clean_exit"], row["cleanup"])
            except Exception as error:
                report["errors"][name + "-cleanup"] = repr(error)
            finally:
                fixtures.close()
    report["inputs_unchanged"] = pins == inputs(args.rook) and (
        baseline_pins == inputs(args.baseline) if args.baseline else True
    )
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    require(not report["errors"] and report["inputs_unchanged"], report["errors"])
    print("DOM, CSS cascade and native AI attribute selector checks passed.")


if __name__ == "__main__":
    main()
