#!/usr/bin/env python3
"""Verify the reference element, inclusive ancestor matching and native input."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/scoped-selectors.html"
READY = ':scope > body #order > button[data-state="ready"]'
SHARED_WORKFLOW = """
JSON.stringify(Array.from(document.querySelectorAll('button[data-state]'), button => {
  const owner = button.closest('.item');
  return [button.id, button.matches('button[data-state="pending"]'), owner.id,
          owner.querySelector(':scope > button').id];
}))
"""
JS = """
JSON.stringify((() => {
  const order = document.getElementById('order');
  const approve = document.getElementById('approve');
  const caption = document.getElementById('caption');
  const inner = orderShadow.querySelector('#inside-button');
  const fragment = document.createDocumentFragment();
  const detached = document.createElement('aside');
  detached.innerHTML = '<b id="detached"></b>';
  fragment.append(detached);
  const separate = document.createElement('template').content.ownerDocument;
  const getIds = nodes => Array.from(nodes, node => node.id || node.localName);
  const id = node => node?.id ?? null;
  const error = run => { try { run(); return 'accepted'; } catch (e) { return e.name; } };
  return {
    methods: [typeof approve.matches, typeof approve.closest],
    documentScope: getIds(document.querySelectorAll(':scope')),
    inertDocument: [getIds(separate.querySelectorAll(':scope')), separate.documentElement === null],
    elementScope: getIds(order.querySelectorAll(':scope')),
    direct: getIds(order.querySelectorAll(':is(:scope) > button')),
    outsideAncestor: getIds(order.querySelectorAll('main > :scope > button')),
    fragmentScope: getIds(fragment.querySelectorAll(':scope > aside')),
    shadowScope: getIds(orderShadow.querySelectorAll(':scope > div')),
    shadowParent: id(inner.closest('#inside')),
    shadowBoundary: id(inner.closest('.outside')),
    lightParent: id(document.getElementById('light').closest('.outside')),
    closest: [id(caption.closest('#orders, button, #order')), id(caption.closest(':scope')), id(caption.closest(':scope > span')), id(caption.closest('main > article'))],
    matches: [approve.matches(':scope'), approve.matches('main > article > button'), approve.matches(':is(:scope):has(> span)'), approve.matches('button::before'), approve.webkitMatchesSelector('button')],
    detached: [id(detached.firstElementChild.closest('aside')), detached.firstElementChild.matches('aside > :scope'), detached.matches(':root')],
    syntax: [error(() => approve.matches('[')), error(() => approve.closest('button,>')), error(() => order.querySelector('['))],
    argument: [error(() => approve.matches()), error(() => approve.closest(Symbol())), error(() => Element.prototype.closest.call(document, 'body'))],
    computed: getComputedStyle(document.getElementById('status')).color,
  };
})())
"""
EXPECTED = {
    "methods": ["function", "function"], "documentScope": ["html"], "inertDocument": [[], True],
    "elementScope": [], "direct": ["approve", "cancel"], "outsideAncestor": ["approve", "cancel"],
    "fragmentScope": [], "shadowScope": [], "shadowParent": "inside",
    "shadowBoundary": None, "lightParent": "host",
    "closest": ["approve", "caption", None, "order"],
    "matches": [True, True, True, False, True],
    "detached": ["", True, False], "syntax": ["SyntaxError"] * 3, "argument": ["TypeError"] * 3,
    "computed": "rgb(0, 128, 0)",
}


def run(browser, row, baseline):
    browser.navigate(browser.origin + FIXTURE)
    if baseline:
        row["methods"] = json.loads(browser.evaluate(
            "JSON.stringify([typeof Element.prototype.matches, typeof Element.prototype.closest])"
        ))
        require(row["methods"] == ["undefined", "undefined"], row)
        return
    row["result"] = json.loads(browser.evaluate(JS))
    for key, expected in EXPECTED.items():
        require(row["result"].get(key) == expected, (browser.engine, key, row["result"].get(key), expected))
    if browser.engine == "rook":
        waiting = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)
        row["ready_before"] = waiting["condition_met"]
        nodes = waiting["page"]["snapshot"]["nodes"]
        button_ref = next(n["ref"] for n in nodes if n["attributes"].get("id") == "approve")
        browser.rook_page_call("rook_click", ref=button_ref)
        row["ready_after"] = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)["condition_met"]
        extracted = browser.rook_page_call("rook_extract", selector=":scope > body #status")
        row["text"] = json.loads(extracted["page"]["result"])
        require((row["ready_before"], row["ready_after"], row["text"]) ==
                (False, True, ["order approved"]), row)
        reply = browser.client.call("tools/call", {
            "name": "rook_evaluate", "arguments": {
                "session": browser.session, "source": "document.body.matches('a'.repeat(1025))",
            },
        })["result"]
        page = json.loads(reply["content"][0]["text"])["page"]
        row["byte_limit"] = {"error": page["error"], "realm_valid": page["realm_valid"]}
        require(reply["isError"] and row["byte_limit"] == {
            "error": "QuotaExceededError: selector byte limit exceeded", "realm_valid": False,
        }, row["byte_limit"])
    else:
        row["text"] = json.loads(browser.evaluate("""
            document.getElementById('caption').click();
            JSON.stringify(document.getElementById('status').textContent)
        """))
        require(row["text"] == "order approved", row)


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
    pins = {str(binary): inputs(binary) for binary in {args.rook, args.baseline} if binary}
    rows, errors = {}, {}
    for name, binary in engines.items():
        fixtures = Fixtures()
        browser = None
        row = rows[name] = {}
        try:
            browser = ReferenceBrowser("rook" if name == "baseline" else name, binary, fixtures.origin)
            row["version"] = browser.metadata
            run(browser, row, name == "baseline")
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
    print("Scoped selectors, ancestor matching and native action verified.")


if __name__ == "__main__":
    main()
