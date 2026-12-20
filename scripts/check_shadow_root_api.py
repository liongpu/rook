#!/usr/bin/env python3
"""Compare standard shadow-root APIs and the selector reset on an owned page."""
import argparse
import hashlib
import json
from pathlib import Path

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "shadow-root-api.html"

PROBE = """JSON.stringify((() => {
    const id = value => document.getElementById(value);
    const failure = callback => {
        try { callback(); return null; } catch (error) { return error.name; }
    };
    const host = id("declarative");
    const root = host.shadowRoot;
    const field = root.getElementById("field");
    const sizing = getComputedStyle(field);
    const rendered = [sizing.boxSizing, field.getBoundingClientRect().width, sizing.color];
    field.focus();
    const declarative = {
        type: root instanceof ShadowRoot && root instanceof DocumentFragment,
        mode: root.mode,
        host: root.host === host,
        root: field.getRootNode() === root,
        composed: field.getRootNode({composed: true}) === document,
        owner: field.ownerDocument === document && root.isConnected && root.parentNode === null,
        scope: document.querySelector("#field") === null && !host.contains(field),
        pseudoList: root.querySelectorAll("#field, ::before").length,
        serialized: root.innerHTML.includes('id="field"') && !host.innerHTML.includes('id="field"'),
        focus: document.activeElement === host && root.activeElement === field,
        clone: host.cloneNode(true).shadowRoot === null,
        invalidAdopt: failure(() => document.adoptNode(root)),
    };

    const foreign = document.cloneNode(false);
    const destination = foreign.createElement("div");
    foreign.append(destination);
    declarative.transfer = destination.appendChild(root) === root && root.childNodes.length === 0 &&
        host.shadowRoot === root && root.ownerDocument === document &&
        field.ownerDocument === foreign && destination.contains(field);
    const adopted = document.adoptNode(field);
    declarative.adoptedChild = adopted === field && field.ownerDocument === document && field.parentNode === null;

    const closedHost = id("closed");
    const closed = {
        hidden: closedHost.shadowRoot === null && id("closed-light").assignedSlot === null,
        mismatch: failure(() => closedHost.attachShadow({mode: "open"})),
    };
    const reclaimed = closedHost.attachShadow({mode: "closed"});
    closed.reused = reclaimed.mode === "closed" && reclaimed.host === closedHost &&
        reclaimed.children.length === 0 && closedHost.shadowRoot === null;

    const dynamic = id("dynamic");
    const assigned = document.createElement("strong");
    assigned.id = "assigned";
    assigned.setAttribute("slot", "item");
    dynamic.append(assigned);
    const open = dynamic.attachShadow({mode: "open"});
    open.innerHTML = '<slot id="named" name="item"></slot>' +
        '<slot id="fallback"><slot name="unused"><b id="fallback-child"></b></slot></slot>';
    const named = open.getElementById("named");
    const fallback = open.getElementById("fallback");
    const slots = {
        identity: open === dynamic.shadowRoot && open.getRootNode() === open,
        named: named.assignedNodes()[0] === assigned && named.assignedElements()[0] === assigned,
        assignedSlot: assigned.assignedSlot === named,
        fallback: fallback.assignedNodes().length === 0 &&
            fallback.assignedElements({flatten: true})[0].id === "fallback-child",
    };
    const text = document.createTextNode("text");
    dynamic.append(text);
    slots.text = text.assignedSlot === fallback && fallback.assignedNodes()[0] === text &&
        fallback.assignedElements().length === 0;
    assigned.setAttribute("slot", "absent");
    slots.reassigned = named.assignedNodes().length === 0 && assigned.assignedSlot === null;

    open.innerHTML = '<meta http-equiv="Content-Security-Policy" content="script-src none">' +
        '<script>window.shadowInert = false;</script>';
    const internal = document.createElement("script");
    internal.textContent = "window.closedScriptRan = document.currentScript === null";
    reclaimed.append(internal);
    const inserted = document.createElement("script");
    inserted.textContent = "window.lightScriptRan = document.currentScript !== null";
    document.body.append(inserted);
    return {
        rendered, declarative, closed, slots,
        scriptPolicy: typeof window.shadowInert === "undefined" &&
            window.lightScriptRan === true && window.closedScriptRan === true,
        invalidMode: failure(() => id("ineligible").attachShadow({mode: "other"})),
        invalidHost: failure(() => id("ineligible").attachShadow({mode: "open"})),
        duplicate: failure(() => dynamic.attachShadow({mode: "open"})),
    };
})())"""

EXPECTED = {
    "rendered": ["border-box", 120, "rgb(0, 128, 0)"],
    "declarative": dict.fromkeys(
        ("type", "host", "root", "composed", "owner", "scope", "serialized", "focus", "clone", "transfer", "adoptedChild"), True
    ) | {"mode": "open", "invalidAdopt": "HierarchyRequestError", "pseudoList": 1},
    "closed": {"hidden": True, "mismatch": "NotSupportedError", "reused": True},
    "slots": dict.fromkeys(("identity", "named", "assignedSlot", "fallback", "text", "reassigned"), True),
    "scriptPolicy": True,
    "invalidMode": "TypeError",
    "invalidHost": "NotSupportedError",
    "duplicate": "NotSupportedError",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    pins = inputs(args.rook)
    fixtures = Fixtures()
    report = {"pins": pins, "expected": EXPECTED, "engines": {}}
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            row = report["engines"][engine] = {"build": browser.metadata}
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                row["result"] = json.loads(browser.evaluate(PROBE))
                row["matches"] = row["result"] == EXPECTED
                row["transfers"] = fixtures.counts(engine).get(f"/{FIXTURE}", 0)
            finally:
                row["cleanup"] = browser.close()
    finally:
        fixtures.close()
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n")
    require(inputs(args.rook) == pins, "Fixture or browser inputs changed")
    for engine, row in report["engines"].items():
        differences = {key: value for key, value in row["result"].items() if EXPECTED.get(key) != value}
        require(row["matches"] and row["transfers"] == 1 and row["cleanup"]["clean_exit"], (engine, differences))
    print("Matched shadow-root APIs, scoped selector reset, and fragment script policy in Rook, Chrome and Firefox")


if __name__ == "__main__":
    main()
