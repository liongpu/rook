#!/usr/bin/env python3
"""Verify native form-state selectors, selector-driven action and live CSS."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from mcp_client import McpToolError
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/form-selectors.html"
READY = "#checkout:has(#box:checked) #apply:enabled"
MUTATE = """
document.getElementById('other-radio').checked = true;
document.getElementById('choices').value = 'second';
document.getElementById('progress').setAttribute('value', '0.5');
"""
SHARED_WORKFLOW = f"""JSON.stringify((() => {{
  const read = () => {json.dumps([READY, "#choices option:checked", "#other-radio:checked"])}
    .map(selector => Array.from(document.querySelectorAll(selector), e => e.id));
  document.getElementById('choices').value = 'first';
  const before = read();
  document.getElementById('box').checked = true;
  {MUTATE}
  return [before, read()];
}})())"""
SHARED_EXPECTED = [[[], ["first-option"], []], [["apply"], ["second-option"], ["other-radio"]]]
CASES = {
    READY: ([], ["apply"]),
    "#apply:enabled": (["apply"], ["apply"]),
    "#delivery:disabled, #blocked:disabled, #nested:disabled, #nested-input:disabled":
        (["delivery", "blocked", "nested", "nested-input"],) * 2,
    "#inherited-group:disabled, #inherited-option:disabled":
        (["inherited-group", "inherited-option"],) * 2,
    "#blocked-group:disabled, #blocked-option:disabled": (["blocked-group", "blocked-option"],) * 2,
    "#manual:disabled, #manual:enabled": ([], []),
    "#box:required, #radio:required, #other-radio:required, #hidden:required": (["box", "radio"],) * 2,
    "#notes:optional, #hidden:optional, #range:optional, #apply:optional": (["notes"],) * 2,
    "#mixed:checked": (["mixed"],) * 2,
    "#mixed:indeterminate": (["mixed"],) * 2,
    "#choices option:checked": (["first-option"], ["second-option"]),
    "#radio:indeterminate, #other-radio:indeterminate, #solo:indeterminate":
        (["radio", "other-radio", "solo"], ["solo"]),
    "#progress:indeterminate": (["progress"], []),
    "button:default, input:default, option:default": (["first-submit", "mixed"],) * 2,
    "#box:checked, #other-radio:checked": ([], ["box", "other-radio"]),
}
REFERENCE_DIFFERENCES = {
    "chrome": {
        "#notes:optional, #hidden:optional, #range:optional, #apply:optional":
            (["apply", "hidden", "range", "notes"],) * 2,
        "#mixed:checked": ([], []),
    },
    "firefox": {"#inherited-group:disabled, #inherited-option:disabled": ([], [])},
}


def inspect(browser):
    expression = f"""
    JSON.stringify({{
      queries: {json.dumps(list(CASES))}.map(s => {{
        try {{ return Array.from(document.querySelectorAll(s), e => e.id); }}
        catch (error) {{ return 'invalid'; }}
      }}),
      color: getComputedStyle(document.getElementById('status')).color,
      text: document.getElementById('status').textContent,
    }})
    """
    row = json.loads(browser.evaluate(expression))
    row["queries"] = dict(zip(CASES, row["queries"], strict=True))
    return row


def reference(page, id_):
    return next(node["ref"] for node in page["page"]["snapshot"]["nodes"] if node["attributes"].get("id") == id_)


def workflow(browser, row, baseline=False):
    row["before"] = inspect(browser)
    native = browser.engine == "rook" and not baseline
    if native:
        page = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)
        row["wait_before"] = page["condition_met"]
        original = reference(page, "apply")
        browser.rook_page_call("rook_click", ref=reference(page, "box"))
    else:
        browser.evaluate("document.getElementById('box').checked = true; true")
    browser.evaluate(MUTATE + " true")
    if native:
        page = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)
        row["wait_after"] = page["condition_met"]
        row["stale_denied"] = denied_click(browser, original, "stale")
        fresh = browser.rook_page_call("rook_snapshot")
        row["disabled_denied"] = denied_click(browser, reference(fresh, "blocked"), "action target disabled")
        fresh = browser.rook_page_call("rook_snapshot")
        browser.rook_page_call("rook_click", ref=reference(fresh, "apply"))
        extract = browser.rook_page_call("rook_extract", selector="#checkout:has(#box:checked) #status")
        row["extracted"] = json.loads(extract["page"]["result"])
    elif not baseline:
        browser.evaluate("document.getElementById('blocked').click(); document.getElementById('apply').click(); true")
    row["after"] = inspect(browser)


def denied_click(browser, ref, expected):
    try:
        browser.rook_page_call("rook_click", ref=ref)
    except McpToolError as failure:
        require(expected in str(failure), str(failure))
        return True
    raise RuntimeError("Control click should have been rejected")


def verify(name, row):
    if name == "baseline":
        require(row["after"]["queries"][READY] == "invalid", row)
        require(row["after"]["color"] == "rgb(0, 0, 255)", row)
        return
    cases = {**CASES, **REFERENCE_DIFFERENCES.get(name, {})}
    for phase, key in enumerate(("before", "after")):
        for selector, outcomes in cases.items():
            require(row[key]["queries"][selector] == outcomes[phase],
                    (name, key, selector, row[key]["queries"][selector], outcomes[phase]))
    require(row["before"]["color"] == "rgb(0, 0, 255)" and row["before"]["text"] == "Waiting", row)
    require(row["after"]["color"] == "rgb(0, 128, 0)" and row["after"]["text"] == "Delivery applied", row)
    if name == "rook":
        require(not row["wait_before"] and row["wait_after"] and row["stale_denied"]
                and row["disabled_denied"] and row["extracted"] == ["Delivery applied"], row)


def run_fixture(binary, name, row):
    fixtures = Fixtures()
    browser = None
    engine = "rook" if name == "baseline" else name
    try:
        browser = ReferenceBrowser(engine, binary, fixtures.origin)
        row["version"] = browser.metadata
        browser.navigate(fixtures.origin + FIXTURE)
        workflow(browser, row, baseline=name == "baseline")
        row["transfers"] = fixtures.counts(engine)
        require(row["transfers"].get(FIXTURE) == 1, row["transfers"])
        verify(name, row)
    finally:
        try:
            if browser is not None:
                row["cleanup"] = browser.close()
                require(row["cleanup"]["clean_exit"], row["cleanup"])
        finally:
            fixtures.close()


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
        row = report["results"][name] = {}
        try:
            run_fixture(binary, name, row)
        except Exception as error:
            report["errors"][name] = repr(error)
    report["inputs_unchanged"] = pins == inputs(args.rook) and (
        baseline_pins == inputs(args.baseline) if args.baseline else True
    )
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    require(not report["errors"] and report["inputs_unchanged"], report["errors"])
    print("Form-state selectors, cascade, native click and reference expiry verified.")


if __name__ == "__main__":
    main()
