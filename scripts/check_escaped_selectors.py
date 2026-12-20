#!/usr/bin/env python3
"""Compare native CSS identifiers, CSS.escape, cascade and escaped MCP selection."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "/escaped-selectors.html"
TARGET = r"#order\:open > .button\[ok\]#approve\:a\.1[data-state=ready]"
QUERIES = {
    r"#\31 23": ["digits"],
    r"#\00003123": ["digits"],
    "#\\31\r\n23": ["digits"],
    "#\\31\f23": ["digits"],
    r"#\31  .outside": ["descendant"],
    r"#\31 .inside": ["one"],
    r"#\31 .outside": [],
    r"#list\,a\), #a\'b": ["list", "quote"],
    r"p:is(#list\,a\), #a\\b)": ["list", "backslash"],
    r"p:not(#list\,a\)):where(#list\,a\), #a\'b)": ["quote"],
    r"article:has(> .button\[ok\])": ["order"],
    r"article:nth-child(1 of .hover\:bg-sky-700)": ["order"],
    r"#order\:open > .button\[ok\]#approve\:a\.1": ["button"],
    r".hover\:bg-sky-700": ["order"],
    r".caf\e9": ["order"],
    ".café": ["order"],
    "café": ["custom"],
    r"\63 afé": ["custom"],
    r"svg > linear\47 radient": ["foreign"],
    r"svg > linear\67 radient": [],
    r"#trail\ ": ["space"],
    r"#trail\20": ["space"],
    r"#\- .--ok": [],
    r"#\-.--ok": ["dash"],
    r"#\1d306": ["astral"],
    "#a b": ["nbsp"],
    "#eof\\": ["replacement"],
    "#eof\0": ["replacement"],
    r"#eof\0, #eof\d800, #eof\110000": ["replacement"],
    r".caf/**/é": "SyntaxError",
    r"#/**/123": "SyntaxError",
    "#123": "SyntaxError",
    r".123": "SyntaxError",
    "#order\\\n:open": "SyntaxError",
    "#order\\\r\n:open": "SyntaxError",
}
ESCAPES = [
    ["", ""], ["-", r"\-"], ["--", "--"], ["0a", r"\30 a"],
    ["-2", r"-\32 "], ["a-2", "a-2"], ["\0", "�"],
    ["\x01\t\n\x0b\x1f\x7f", r"\1 \9 \a \b \1f \7f "],
    ["#a.b [c]:d,", r"\#a\.b\ \[c\]\:d\,"], ["a\\b", r"a\\b"],
    ["café\U0001d306💡", "café\U0001d306💡"], ["a b", "a b"], ["\ud800", "\ud800"],
]


def inspect(browser):
    source = rf"""JSON.stringify((() => {{
      const doc = document;
      const ids = list => Array.from(list, node => node.getAttribute('data-key'));
      const attempt = fn => {{ try {{return fn()}} catch (error) {{return error.name}} }};
      const button = doc.getElementById('approve:a.1');
      const owner = button.closest('#order\\:open');
      const properties = [
        getComputedStyle(doc.getElementById('123')).color,
        getComputedStyle(doc.querySelector('.outside')).color,
        getComputedStyle(doc.getElementById('1')).color,
        getComputedStyle(doc.getElementById('trail ')).color,
        getComputedStyle(owner).fontWeight,
        getComputedStyle(button, '::before').content,
      ];
      const escape = CSS.escape;
      const cases = {json.dumps([source for source, _ in ESCAPES])};
      return {{
        queries: {json.dumps(list(QUERIES))}.map(selector => attempt(() => ids(doc.querySelectorAll(selector)))),
        escapes: cases.map(value => escape(value)),
        api: [escape.length, escape.name, attempt(() => escape()), attempt(() => escape(Symbol())),
              escape({{toString() {{return '0a'}}}}), escape(undefined), escape(null)],
        roundtrip: ['123','approve:a.1','list,a)','trail ','-','a\\b',String.fromCodePoint(0x1d306),'a b']
          .map(id => doc.querySelector('#' + escape(id)) === doc.getElementById(id)),
        standalone: [button.matches('.button\\[ok\\]'), owner.id,
                     ids(owner.querySelectorAll(':scope > #approve\\:a\\.1'))],
        properties,
      }};
    }})())"""
    actual = json.loads(browser.evaluate(source))
    for (selector, expected), result in zip(QUERIES.items(), actual["queries"], strict=True):
        if browser.engine == "chrome" and selector == r"svg > linear\67 radient":
            expected = ["foreign"]
        require(result == expected, (browser.engine, selector, result, expected))
    actual["queries"] = dict(zip(QUERIES, actual["queries"], strict=True))
    require(actual["escapes"] == [expected for _, expected in ESCAPES],
            (browser.engine, "serialization", actual["escapes"]))
    require(actual["api"] == [1, "escape", "TypeError", "TypeError", r"\30 a", "undefined", "null"], actual["api"])
    require(actual["roundtrip"] == [True] * 8, actual["roundtrip"])
    require(actual["standalone"] == [True, "order:open", ["button"]], actual["standalone"])
    require(actual["properties"] == ["rgb(0, 128, 0)", "rgb(0, 0, 255)", "rgb(128, 0, 128)",
                                     "rgb(0, 128, 128)", "700", '"Review: "'], actual["properties"])
    return actual


def native_action(browser):
    before = browser.rook_page_call("rook_wait", selector=TARGET, timeout_ms=0)["condition_met"]
    browser.evaluate("document.getElementById('approve:a.1').setAttribute('data-state','ready'); true")
    wait = browser.rook_page_call("rook_wait", selector=TARGET, timeout_ms=0)
    ref = next(node["ref"] for node in wait["page"]["snapshot"]["nodes"]
               if node["attributes"].get("id") == "approve:a.1")
    browser.rook_page_call("rook_click", ref=ref)
    text = browser.rook_page_call("rook_extract", selector=r"#status\:result")
    actual = [before, wait["condition_met"], json.loads(text["page"]["result"])]
    require(actual == [False, True, ["Approved order"]], actual)
    return actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--engines", nargs="+", choices=("rook", "chrome", "firefox"),
                        default=("rook", "chrome", "firefox"))
    args = parser.parse_args()
    pins = inputs(args.rook)
    rows, errors = {}, {}
    for engine in args.engines:
        fixtures = Fixtures()
        browser = None
        row = rows[engine] = {}
        try:
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            row["version"] = browser.metadata
            browser.navigate(fixtures.origin + FIXTURE)
            row["checks"] = inspect(browser)
            if engine == "rook":
                row["native_action"] = native_action(browser)
            row["transfers"] = fixtures.counts(engine)
            require(row["transfers"].get(FIXTURE) == 1, row["transfers"])
        except Exception as error:
            errors[engine] = repr(error)
        finally:
            try:
                if browser is not None:
                    row["cleanup"] = browser.close()
                    require(row["cleanup"]["clean_exit"], row["cleanup"])
            except Exception as error:
                errors[engine + "-cleanup"] = repr(error)
            finally:
                fixtures.close()
    unchanged = pins == inputs(args.rook)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(dict(pins=pins, results=rows, errors=errors, inputs_unchanged=unchanged), indent=2) + "\n")
    require(not errors and unchanged, errors)
    print("Escaped CSS selectors, cascade, CSS.escape and native action verified.")


if __name__ == "__main__":
    main()
