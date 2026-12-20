#!/usr/bin/env python3
"""Compare positional selection, nth-filter specificity and native AI action."""
import argparse
from itertools import product
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/positional-selectors.html"
READY = ":scope > body main #orders > tr:nth-child(2 of .eligible) button[data-state=ready]"
MUTATE = """
document.getElementById('a').classList.remove('eligible');
document.getElementById('third').setAttribute('data-state', 'ready');
"""
SHARED_WORKFLOW = f"""JSON.stringify((() => {{
  const inspect = () => [...document.querySelectorAll('#orders > tr:nth-child(odd)')]
    .map(row => row.id);
  const before = inspect();
  document.getElementById('a').remove();
  return [before, inspect()];
}})())"""
BASE_EXPECTED = [["a", "b", "d"], ["skip", "c", "e"]]
FIXED = {
    "#orders > tr:nth-child(even)": ["skip", "c", "e"],
    "#orders > tr:nth-child(2n + 1)": ["a", "b", "d"],
    "#orders > tr:nth-child(2n/**/+1)": ["a", "b", "d"],
    "#orders > tr:nth-child(+/**/n)": ["a", "skip", "b", "c", "d", "e"],
    "#orders > tr:nth-child(0n+3)": ["b"],
    "#orders > tr:nth-child(-2n + 6)": ["skip", "c", "e"],
    "#orders > tr:nth-child(+N- 2)": ["a", "skip", "b", "c", "d", "e"],
    "#orders > tr:nth-child(-n)": [],
    "#orders > tr:nth-child(0n+0)": [],
    "#orders > tr:nth-last-child(2 of :not([hidden]))": ["d"],
    "#orders > tr:nth-child(even of :nth-child(-n+5))": ["skip", "c"],
    "#mixed > a:nth-of-type(2)": ["html-second", "svg-second"],
    "#mixed > a:nth-last-of-type(1)": ["html-second", "svg-second"],
    "#mixed > a:first-of-type": ["html-first", "svg-first"],
    "#mixed > a:last-of-type": ["html-second", "svg-second"],
    "#mixed > a:only-of-type": [],
    "tr:nth-of-type(1 of .eligible)": "invalid",
    "tr:nth-child(2 n)": "invalid",
    "tr:nth-child(+ 2n)": "invalid",
    "tr:nth-child(n + -1)": "invalid",
    "tr:nth-child(1.5n)": "invalid",
    "tr:nth-child(1e1)": "invalid",
    "tr:nth-child(2 of)": "invalid",
    "tr:nth-child(2 of .eligible,)": "invalid",
    "tr:nth-child(1 of ::before)": "invalid",
    "tr:has(:nth-child(1 of :has(td)))": "invalid",
}
MOVING = {
    "#orders > tr:nth-child(odd of .eligible)": [["a", "c"], ["b", "e"]],
    "#orders > tr:nth-child(2 of/**/.eligible)": [["b"], ["c"]],
    "#orders > tr:nth-child(2 of.eligible)": [["b"], ["c"]],
    "#orders > tr:nth-child(1 of tr.eligible + tr.eligible)": [["c"], ["c"]],
    READY: [[], ["third"]],
}


def formula_matrix(eligible):
    rows = ["a", "skip", "b", "c", "d", "e"]
    expected = {}
    for reverse, filtered, step, offset in product(
        (False, True), (False, True), (-4, -2, -1, 0, 1, 2, 3, 8), (-8, -3, 0, 1, 2, 4, 7),
    ):
        group = eligible if filtered else rows
        order = group[::-1] if reverse else group
        kind = "nth-last-child" if reverse else "nth-child"
        suffix = " of .eligible" if filtered else ""
        selector = f"#orders > tr:{kind}({step}n{offset:+d}{suffix})"
        hits = set()
        for index, row in enumerate(order, 1):
            delta = index - offset
            if (delta == 0 if step == 0 else delta % step == 0 and delta // step >= 0):
                hits.add(row)
        expected[selector] = [row for row in group if row in hits]
    return expected


MATRIX = (formula_matrix(["a", "b", "c", "e"]), formula_matrix(["b", "c", "e"]))


def inspect(browser):
    selectors = [*FIXED, *MOVING, *MATRIX[0]]
    source = f"""
      JSON.stringify((() => {{
        const byIds = xs => Array.from(xs, e => e.id);
        const root = document.getElementById('orders');
        const detached = document.createElement('p');
        return {{
          queries: {json.dumps(selectors)}.map(selector => {{
            try {{ return byIds(document.querySelectorAll(selector)); }}
            catch (error) {{ return error.name === 'SyntaxError' ? 'invalid' : error.name; }}
          }}),
          scoped: byIds(root.querySelectorAll(':scope > :nth-child(2 of :scope > tr.eligible)')),
          standalone: detached.matches(':first-child:last-child:only-child:nth-of-type(1):nth-last-child(1)'),
          colors: ['b','c'].map(id => getComputedStyle(document.getElementById(id)).color),
        }};
      }})())
    """
    result = json.loads(browser.evaluate(source))
    result["queries"] = dict(zip(selectors, result["queries"], strict=True))
    return result


def workflow(browser, row, baseline):
    browser.navigate(browser.origin + FIXTURE)
    if baseline:
        row["selector_error"] = browser.evaluate("""
            (() => {
              try { document.querySelector('tr:nth-child(2 of .eligible)'); }
              catch (error) { return error.name; }
            })()
        """)
        require(row["selector_error"] == "SyntaxError", row)
        return
    row["before"] = inspect(browser)
    if browser.engine == "rook":
        page = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)
        row["wait_before"] = page["condition_met"]
    browser.evaluate(MUTATE + " true")
    row["after"] = inspect(browser)
    for index, stage in enumerate(("before", "after")):
        actual = row[stage]
        expected_queries = {**FIXED, **{key: values[index] for key, values in MOVING.items()}, **MATRIX[index]}
        if browser.engine == "chrome":
            expected_queries["tr:nth-child(1 of ::before)"] = []
        for selector, expected in expected_queries.items():
            require(actual["queries"][selector] == expected,
                    (browser.engine, stage, selector, actual["queries"][selector], expected))
        require(actual["scoped"] == (["b"] if index == 0 else ["c"]), actual)
        require(actual["standalone"] is True, actual)
        require(actual["colors"] == (["rgb(0, 128, 0)", "rgb(0, 0, 255)"] if index == 0
                                     else ["rgb(0, 0, 255)", "rgb(0, 128, 0)"]), actual)
    if browser.engine == "rook":
        page = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)
        row["wait_after"] = page["condition_met"]
        ref = next(node["ref"] for node in page["page"]["snapshot"]["nodes"]
                   if node["attributes"].get("id") == "third")
        browser.rook_page_call("rook_click", ref=ref)
        extracted = browser.rook_page_call("rook_extract", selector=":scope > body main #status")
        row["text"] = json.loads(extracted["page"]["result"])
        require((row["wait_before"], row["wait_after"], row["text"]) ==
                (False, True, ["Reviewed Gamma"]), row)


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
    pins = {str(binary): inputs(binary) for binary in set(engines.values())}
    rows, errors = {}, {}
    for name, binary in engines.items():
        fixtures = Fixtures()
        browser = None
        row = rows[name] = {}
        try:
            browser = ReferenceBrowser("rook" if name == "baseline" else name, binary, fixtures.origin)
            row["version"] = browser.metadata
            workflow(browser, row, name == "baseline")
            row["transfers"] = fixtures.counts(browser.engine)
            require(row["transfers"].get(FIXTURE) == 1, row["transfers"])
        except Exception as error:
            errors[name] = repr(error)
        finally:
            try:
                if browser is not None:
                    row["cleanup"] = browser.close()
                    require(row["cleanup"]["clean_exit"], row["cleanup"])
            except Exception as error:
                errors[name + "-cleanup"] = repr(error)
            finally:
                fixtures.close()
    unchanged = all(pins[path] == inputs(Path(path)) for path in pins)
    args.output.write_text(json.dumps(dict(pins=pins, results=rows, errors=errors, inputs_unchanged=unchanged), indent=2) + "\n")
    require(not errors and unchanged, errors)
    print("Positional selectors, cascade and native action verified.")


if __name__ == "__main__":
    main()
