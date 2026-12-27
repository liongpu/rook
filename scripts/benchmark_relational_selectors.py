#!/usr/bin/env python3
"""Measure equal navigation and relational DOM selection through MCP."""
import argparse
from datetime import datetime, timezone
from functools import partial
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True

from benchmark_browsers import probe_memory_sampler
from benchmark_document_history import measure
from benchmark_iframe_session import OBSCURA_SHA256
from benchmark_warm_browsers import Browser, Mismatch
from check_form_selectors import FIXTURE as FORM_FIXTURE, SHARED_EXPECTED, SHARED_WORKFLOW
from check_positional_selectors import FIXTURE as POSITION_FIXTURE, SHARED_WORKFLOW as POSITION_WORKFLOW
from check_relational_selectors import DOM_EXPECTED, DOM_WORKFLOW, FIXTURE
from check_session_open import require, server
from check_scoped_selectors import FIXTURE as SCOPE_FIXTURE, SHARED_WORKFLOW as SCOPE_WORKFLOW
from checkpoint import frozen

ROOT = Path(__file__).resolve().parents[1]


class SelectorBrowser(Browser):
    def __init__(self, engine, binary, origin, requests, *, route, source, expected):
        super().__init__("rook" if engine == "baseline" else engine, binary, origin, {})
        self.requests = requests
        self.route = route
        self.source = source
        self.expected = expected

    def workflow(self, _profile, origin):
        start = len(self.requests)
        if self.engine == "rook":
            self.rook("navigate", url=origin + self.route, capture_snapshot=False)
            response = self.rook("evaluate", source=self.source, capture_snapshot=False)
            actual = json.loads(response["page"]["result"])
        else:
            self.navigate(origin + self.route)
            actual = self.evaluate(self.source)
        requests = self.requests[start:]
        if actual != self.expected or requests != [["GET", self.route, 200]]:
            raise Mismatch("DOM and GET transcript", [actual, requests],
                           [self.expected, [["GET", self.route, 200]]])
        return {"actual": actual, "requests": requests}


def catalog(extra_cards):
    markup = (ROOT / "benchmarks" / "fixtures" / FIXTURE[1:]).read_text()
    content = markup[markup.index("<main"):markup.index("</main>")]
    extra = "".join(
        f'<article class="card" id="other-{index}"><div class="other">'
        f'<button data-state="ready">Order {index}</button></div></article>\n'
        for index in range(extra_cards)
    )
    return ('<!doctype html><meta charset="utf-8"><title>Order status</title>\n'
            + content + extra + "</main>\n").encode()


def form(extra_controls):
    markup = (ROOT / "benchmarks" / "fixtures" / FORM_FIXTURE[1:]).read_text()
    content = markup[markup.index("<button"):markup.index("</form>")]
    extra = "".join(
        f'<label>Alternate delivery {index}<input type="radio" name="delivery-{index}"></label>\n'
        for index in range(extra_controls)
    )
    return ('<!doctype html><meta charset="utf-8"><title>Form control states</title>\n'
            + content + extra + "</form>\n").encode()


def scoped(extra_items):
    markup = (ROOT / "benchmarks" / "fixtures" / SCOPE_FIXTURE[1:]).read_text()
    content = markup[markup.index("<main"):markup.index("</main>")]
    extra = "".join(
        f'<article class="item" id="order-{index}">'
        f'<button id="button-{index}" data-state="pending">Order {index}</button></article>\n'
        for index in range(extra_items)
    )
    return ('<!doctype html><meta charset="utf-8"><title>Scoped delegation</title>\n'
            + content + extra + "</main>\n").encode()


def scoped_expected(extra_items):
    return [
        ["approve", True, "order", "approve"],
        ["cancel", True, "order", "approve"],
        ["queue", True, "second", "queue"],
        *[[f"button-{i}", True, f"order-{i}", f"button-{i}"] for i in range(extra_items)],
    ]


def positional(extra_rows):
    markup = (ROOT / "benchmarks" / "fixtures" / POSITION_FIXTURE[1:]).read_text()
    content = markup[markup.index("<main"):markup.index("</tbody>")]
    extra = "".join(
        f'<tr id="row-{index}"><td>Inventory row {index}</td></tr>\n'
        for index in range(extra_rows)
    )
    return ('<!doctype html><meta charset="utf-8"><title>Inventory positions</title>\n'
            + content + extra + "</tbody></table></main>\n").encode()


def positional_expected(extra_rows):
    ordered = ["a", "skip", "b", "c", "d", "e", *[f"row-{i}" for i in range(extra_rows)]]
    return [ordered[::2], ordered[1::2]]


ESCAPED_ROUTE = "/escaped-workflow.html"


def escaped_workflow(literal):
    if literal:
        class_selector = r"'.task\\:review'"
        first_selector = r"'#artifact\\:0\\.v2'"
        last_selector = r"'#' + last.replace(/[:.]/g, '\\$&')"
    else:
        class_selector = "'.' + CSS.escape('task:review')"
        first_selector = "'#' + CSS.escape('artifact:0.v2')"
        last_selector = "'#' + CSS.escape(last)"
    return f"""JSON.stringify((() => {{
  const selector = {class_selector};
  const inspect = () => Array.from(document.querySelectorAll(selector), node => node.id);
  const before = inspect();
  const first = document.querySelector({first_selector});
  const last = before[before.length - 1];
  if (!first || !first.matches(selector)) return null;
  first.classList.remove('task:review');
  const after = inspect();
  return [before, after, document.querySelector({last_selector}).id];
}})())"""


def escaped(extra_items):
    cards = "".join(
        f'<article class="task:review" id="artifact:{i}.v2">Order {i}</article>'
        for i in range(3 + extra_items)
    )
    return ('<!doctype html><meta charset="utf-8"><title>Order review</title>'
            f'<main>{cards}</main>').encode()


def escaped_expected(extra_items):
    ids = [f"artifact:{i}.v2" for i in range(3 + extra_items)]
    return [ids, ids[1:], ids[-1]]


MUTATION_ROUTE = "/inventory-mutations.html"


def inventory(extra_items, observe):
    markup = "".join(
        f'<article id="part-{i}" data-stock="pending">Item {i}</article>'
        for i in range(3 + extra_items)
    )
    subscribe = """const watch = new MutationObserver(records => {
      globalThis.inventoryChanges = records.map(record => [record.target.id, record.oldValue]);
      watch.disconnect();
    });
    watch.observe(board, {subtree:true, attributeFilter:['data-stock'], attributeOldValue:true});"""
    edit = "for (const part of board.children) part.setAttribute('data-stock','ready');"
    script = (subscribe + edit) if observe else """globalThis.inventoryChanges = Array.from(board.children, part => {
      const old = part.getAttribute('data-stock');
      part.setAttribute('data-stock','ready');
      return [part.id, old];
    });"""
    return ('<!doctype html><meta charset="utf-8"><title>Inventory updates</title>'
            f'<main id="board">{markup}</main><script>(()=>{{const board=document.getElementById("board");'
            f'{script}}})()</script>').encode()


def inventory_expected(extra_items):
    count = 3 + extra_items
    return [[[f"part-{i}", "pending"] for i in range(count)], count]


CASCADE_ROUTE = "/first-layout.html"
CASCADE_WORKFLOW = """JSON.stringify((() => {
  const board = document.getElementById('board');
  const {width, height} = board.getBoundingClientRect();
  const first = getComputedStyle(board.firstElementChild.firstElementChild);
  const last = getComputedStyle(board.lastElementChild.lastElementChild);
  return [width, height, first.color, last.color, last.paddingLeft];
})())"""


def cascade(extra_items):
    document = '''<!doctype html><meta charset="utf-8"><title>Package index</title>
    <style>
      body {margin:0}
      main {width:320px; --accent:rgb(0,96,160);color:var(--accent)}
      .entry {height:16px; line-height:16px}
      .kind {color:rgb(0,96,0);padding-left:2px}
    </style>
    <main id="board">'''
    row = '<div class="entry"><span>path</span><span class="kind">file</span></div>'
    return (document + row * (3 + extra_items) + '</main>').encode()


def cascade_expected(extra_items):
    return [320, (3 + extra_items) * 16, "rgb(0, 96, 160)", "rgb(0, 96, 0)", "2px"]


def fixture(route, body, requests):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            if self.path != route:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)
            requests.append(["GET", self.path, 200])

    return server(Handler)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rook", type=Path, required=True)
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--obscura", type=Path)
    comparison.add_argument("--baseline", type=Path, help="Compare with a second strict Rook executable pair")
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--profile", choices=("catalog", "form", "scoped", "positional", "escaped", "observer", "inventory", "cascade"), default="catalog")
    parser.add_argument("--literal-escapes", action="store_true", help="Supply escapes directly in the escaped profile")
    parser.add_argument("--reverse", action="store_true")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    require(1 <= args.runs <= 100, "Timing trials must be in [1,100]")
    require(not args.literal_escapes or args.profile == "escaped", "Literal escapes require the escaped profile")
    other = "baseline" if args.baseline else "obscura"
    other_binary = args.baseline or args.obscura or ROOT / "target/obscura-baseline/obscura"
    binaries = {"rook": args.rook.resolve(), other: other_binary.resolve()}

    def pins():
        files = {**binaries, "rook-worker": binaries["rook"].with_name("rook-worker")}
        if args.baseline:
            files["baseline-worker"] = binaries["baseline"].with_name("rook-worker")
        return {"source_files_sha256": frozen(),
                "executables_sha256": {name: sha256(path.read_bytes()).hexdigest() for name, path in files.items()}}

    before = pins()
    if not args.baseline:
        require(before["executables_sha256"]["obscura"] == OBSCURA_SHA256, "Obscura v0.2.9 pin mismatch")
    memory_probe = probe_memory_sampler()
    require(memory_probe["verified"], "Memory sampler failed its delayed-process check")
    if args.profile == "form":
        route, source, expected = FORM_FIXTURE, SHARED_WORKFLOW, SHARED_EXPECTED
        document, base_items = form, 0
        scope = "Form workflow starts with an explicit selection and reads eligibility, selectedness and checkedness."
    elif args.profile == "scoped":
        route, source, expected = SCOPE_FIXTURE, SCOPE_WORKFLOW, None
        document, base_items = scoped, 0
        scope = "Scoped workflow matches each button, finds its owning article and queries its scoped first button."
    elif args.profile == "positional":
        route, source, expected = POSITION_FIXTURE, POSITION_WORKFLOW, None
        document, base_items = positional, 6
        scope = "Positional workflow reads every odd table row before and after removing the first row."
    elif args.profile == "escaped":
        route, source, expected = ESCAPED_ROUTE, escaped_workflow(args.literal_escapes), None
        document, base_items = escaped, 3
        scope = "Reads all review cards before and after removing the first card's class, then finds the last card by ID. "
        scope += "Escapes are supplied by the caller." if args.literal_escapes else "Identifiers are escaped with CSS.escape."
    elif args.profile in ("observer", "inventory"):
        observe = args.profile == "observer"
        route, expected = MUTATION_ROUTE, None
        source = "JSON.stringify([globalThis.inventoryChanges ?? null, document.querySelectorAll('[data-stock=ready]').length])"
        document, base_items = partial(inventory, observe=observe), 3
        scope = "An inline script updates all inventory cards and returns the original values of their changed attributes. "
        scope += "The receipt comes from a MutationObserver callback." if observe else "The receipt comes from direct reads before the edits."
    elif args.profile == "cascade":
        route, source, expected = CASCADE_ROUTE, CASCADE_WORKFLOW, None
        document, base_items = cascade, 3
        scope = "First layout of a package index followed by computed color and padding checks. Repeated entries share rule matches and inherit a custom property."
    else:
        route, source, expected = FIXTURE, DOM_WORKFLOW, DOM_EXPECTED
        document, base_items = catalog, 3
        scope = "Catalog workflow reads matching cards before and after a data attribute edit."
    results = {}
    large = 1536 if args.profile == "cascade" else 192
    for extra_items in ((large, 0) if args.reverse else (0, large)):
        body = document(extra_items)
        key = base_items + extra_items
        if args.profile == "positional":
            case_expected = positional_expected(extra_items)
        elif args.profile == "escaped":
            case_expected = escaped_expected(extra_items)
        elif args.profile == "scoped":
            case_expected = scoped_expected(extra_items)
        elif args.profile in ("observer", "inventory"):
            case_expected = inventory_expected(extra_items)
        elif args.profile == "cascade":
            case_expected = cascade_expected(extra_items)
        else:
            case_expected = expected
        browser_factory = partial(SelectorBrowser, route=route, source=source, expected=case_expected)
        result = measure(binaries, 0, args.runs, args.reverse, profile_name=f"{args.profile}-{key}",
                         browser_factory=browser_factory,
                         fixture_factory=lambda _, requests: fixture(route, body, requests),
                         requests_per_workflow=1, engines=tuple(binaries))
        results[key] = {"fixture_sha256": sha256(body).hexdigest(), "fixture_bytes": len(body),
                        "expected_output": case_expected, **result}
        print(f"Completed {args.profile} workflow, profile size {key}", flush=True)

    report = {
        "created_utc": datetime.now(timezone.utc).isoformat(),
        "git_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "inputs_unchanged": pins() == before, "reverse_order": args.reverse, "timing_runs": args.runs,
        "profile": args.profile, "comparison": other,
        "literal_escapes": args.literal_escapes,
        "memory_runs": 5, "throughput_batches": 5, "batch_size": 10, "memory_probe": memory_probe,
        "scope": scope + " One GET and one JS evaluation in a warm MCP process. "
                 "Rook omits navigation and evaluation snapshots. "
                 "RSS sums sampled process-tree RSS, including shared pages. Fixture service is outside the process tree.",
        "expected_output": expected, "results": results, **before,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    require(report["inputs_unchanged"] and all(
        row["eligible"] for result in results.values() for row in result["summary"].values()
    ), "Benchmark did not reach equal, correct output on every workflow")


if __name__ == "__main__":
    main()
