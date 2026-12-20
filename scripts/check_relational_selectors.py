#!/usr/bin/env python3
"""Check :has() in the DOM, stylesheet cascade, shadow scope and native AI."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/relational-selectors.html"
READY = 'article:has(> .actions [data-state="ready"])'
QUERIES = {
    'main:has(article [data-state="ready"])': ['catalog'],
    'article:has(> button)': [],
    'article:has(+ #secondary)': ['primary'],
    'article:has(~ #later)': ['primary', 'secondary'],
    'article:has(+ #secondary > .other button)': ['primary'],
    'article:has(> .actions ~ .other)': [],
    '#primary:has(> .other button)': [],
    'article:has(.actions, .other)': ['primary', 'secondary', 'later'],
    'article:not(:has(.actions))': ['secondary'],
    'article:has(:is(.actions, .other) > button)': ['primary', 'secondary'],
    'article:is(:has(+ .card), #later)': ['primary', 'secondary', 'later'],
    'article:has(> .actions):has(~ #later)': ['primary'],
    '#host:has(.marker)': [],
    '#host:has(> .light-item)': ['host'],
    'article:has(:has(button))': 'invalid',
    'article:has(.actions, :unknown())': 'invalid',
    'article:has(> > div)': 'invalid',
    'article:has(.actions,)': 'invalid',
    'article:has()': 'invalid',
    'article:has(::before)': 'invalid',
}
MUTATE = "document.getElementById('confirm').setAttribute('data-state', 'ready');"
DOM_WORKFLOW = f"""JSON.stringify((() => {{
  const inspect = () => Array.from(document.querySelectorAll({json.dumps(READY)}), a => {{
    const button = a.querySelector('button');
    return [a.id, button.textContent, button.getAttribute('data-state')];
  }});
  const before = inspect();
  {MUTATE}
  return [before, inspect()];
}})())"""
DOM_EXPECTED = [[], [["primary", "Confirm order", "ready"]]]
JS = """
JSON.stringify((() => {
  const query = (root, selector) => {
    try { return Array.from(root.querySelectorAll(selector), el => el.id); }
    catch (error) { return 'invalid'; }
  };
  return {
    queries: QUERIES.map(selector => query(document, selector)),
    scoped: query(document.getElementById('catalog'), 'article:has(~ #later)'),
    shadow: query(orderShadow, '.inside:has(> .marker)'),
    slotted: query(orderShadow, '.inside:has(.light-item)'),
    color: getComputedStyle(document.getElementById('primary')).color,
    hostColor: getComputedStyle(document.getElementById('host')).backgroundColor,
    insideColor: getComputedStyle(orderShadow.querySelector('.inside')).color,
  };
})())
"""


def inspect(browser):
    selectors = [*QUERIES, READY]
    row = json.loads(browser.evaluate(JS.replace("QUERIES", json.dumps(selectors))))
    row["queries"] = dict(zip(selectors, row["queries"], strict=True))
    return row


def workflow(browser, row, baseline):
    row["before"] = inspect(browser)
    if browser.engine == "rook" and not baseline:
        row["wait_before"] = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)["condition_met"]
    browser.evaluate(MUTATE + " document.getElementById('host').classList.add('hot'); true")
    row["after"] = inspect(browser)
    if browser.engine == "rook" and not baseline:
        row["wait_after"] = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)["condition_met"]
        extract = browser.rook_page_call("rook_extract", selector=READY + " button")
        row["extract"] = json.loads(extract["page"]["result"])


def verify(name, row):
    if name == "baseline":
        require(row["after"]["queries"][READY] == "invalid", row)
        require(row["after"]["color"] == "rgb(0, 0, 255)", row)
        return
    for phase, ids, color in (("before", [], "rgb(0, 0, 255)"), ("after", ["primary"], "rgb(0, 128, 0)")):
        expected = {
            "queries": {**QUERIES, READY: ids}, "color": color,
            "scoped": ["primary", "secondary"], "shadow": ["inside"], "slotted": [],
            "hostColor": "rgb(0, 0, 255)" if name == "firefox" else "rgb(0, 128, 0)",
            "insideColor": color,
        }
        for key, value in expected.items():
            require(row[phase][key] == value, (name, phase, key, row[phase][key], value))
    if name == "rook":
        require((row["wait_before"], row["wait_after"], row["extract"]) == (False, True, ["Confirm order"]), row)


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
            row["transfers"] = fixtures.counts(engine)
            require(row["transfers"].get(FIXTURE) == 1, row["transfers"])
            verify(name, row)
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
    print("Relational selectors verified in DOM, CSS and native AI.")


if __name__ == "__main__":
    main()
