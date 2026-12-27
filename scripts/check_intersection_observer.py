#!/usr/bin/env python3
"""Check native observer geometry and controlled lazy loading over owned HTTP."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from check_animation_frames import evaluate_when, rook_tool
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "intersection-observer.html"
IMAGE = "/images/checker.png"
EXPECTED_NESTED = [
    [False, 0, 162, 0],
    [True, 0, 104, 0],
    [True, 900, 32, 72],
    [True, 1000, 0, 80],
    [False, 0, -178, 0],
]


def reference(browser, id_):
    snapshot = rook_tool(browser, "snapshot")["page"]["snapshot"]
    return next(node["ref"] for node in snapshot["nodes"]
                if node["attributes"].get("id") == id_)


def scroll(browser, y, element=None):
    if browser.engine == "rook":
        options = {"ref": reference(browser, element)} if element else {}
        require(rook_tool(browser, "scroll", x=0, y=y, **options)["page"]["ok"], "Native scroll failed")
    elif element:
        browser.evaluate(f"document.getElementById({json.dumps(element)}).scrollTop = {y}")
    else:
        browser.evaluate(f"scrollTo(0, {y})")


def json_value(browser, expression):
    return json.loads(browser.evaluate(f"JSON.stringify({expression})"))


def painted(browser):
    browser.evaluate("""
        globalThis.paintDone = null;
        requestAnimationFrame(() => requestAnimationFrame(() => { globalThis.paintDone = true; }));
    """)
    return evaluate_when(browser, "JSON.stringify(globalThis.paintDone)")


def workflow(browser, url, fixtures):
    before = fixtures.counts(browser.engine).get(IMAGE, 0)
    browser.navigate(url)
    initial = evaluate_when(browser, """
        JSON.stringify(rootMarginInitial !== null && clipInitial !== null &&
                       scrollMarginInitial !== null && viewport.length && nested.length ? {
            nested, viewport, rootMarginInitial, clipInitial, scrollMarginInitial,
            synchronousRecords: syncRecords, entryBrands,
            thresholds: nestedObserver.thresholds
        } : null)
    """)
    expected = {
        "nested": EXPECTED_NESTED[:1], "viewport": [False],
        "rootMarginInitial": [True, 1104, "0px 0px 384px 0px"],
        "clipInitial": [False, 0], "scrollMarginInitial": 213, "synchronousRecords": 0,
        "entryBrands": True, "thresholds": [0, .5, 1],
    }
    require(initial == expected, (browser.engine, initial, expected))
    percentage_margin = evaluate_when(browser, "JSON.stringify(percentMarginInitial)")
    if browser.engine == "rook":
        require(percentage_margin == [True, 1104, "0px 0px 30% 0px"], percentage_margin)
    require(fixtures.counts(browser.engine).get(IMAGE, 0) == before, "Image downloaded before intersection")

    for count, top in enumerate((58, 130, 162, 340), start=2):
        scroll(browser, top, "port")
        observed = evaluate_when(browser, f"JSON.stringify(nested.length >= {count} ? nested : null)")
        require(observed == EXPECTED_NESTED[:count], (browser.engine, top, observed))
    browser.evaluate("nestedObserver.unobserve(document.getElementById('target'));")
    scroll(browser, 0, "port")
    painted(browser)
    require(json_value(browser, "[nested.length, nestedObserver.takeRecords().length]") == [5, 0],
            "Unobserved target delivered another entry")

    scroll(browser, 800)
    if browser.engine == "rook":
        require(rook_tool(browser, "wait", selector="#status[data-loaded]", timeout_ms=2000)["condition_met"],
                "AI wait could not observe the lazy image")
        require(rook_tool(browser, "click", ref=reference(browser, "advance"))["page"]["ok"],
                "AI click after lazy image failed")
    else:
        evaluate_when(browser, 'JSON.stringify(document.getElementById("status").dataset.loaded ?? null)')
        browser.evaluate('document.getElementById("advance").click()')
    final = json_value(browser, "[viewport, document.getElementById('status').textContent]")
    require(final == [[False, True], "Advanced"], (browser.engine, final))
    require(fixtures.counts(browser.engine).get(IMAGE, 0) == before + 1,
            "Expected exactly one successful deferred image transfer")
    return {
        "engine": browser.engine, "initial": initial, "percentage_margin": percentage_margin,
        "nested": observed, "final": final, "correct": True,
    }


def rook_authority(browser):
    rook_tool(browser, "load", html='<div id="target" style="width:40px;height:40px">Observed</div>')
    result = json_value(browser, """(() => {
        const target = document.getElementById("target");
        const out = {};
        for (const [key, test] of [
            ['threshold', () => new IntersectionObserver(() => {}, {threshold:1.5})],
            ['margin', () => new IntersectionObserver(() => {}, {rootMargin:'1em'})],
            ['receiver', () => IntersectionObserver.prototype.observe.call({}, target)],
            ['target', () => new IntersectionObserver(() => {}).observe(document)],
        ]) {
            try { test(); out[key] = 'not-rejected'; } catch (e) { out[key] = e.name; }
        }
        return out;
    })()""")
    require(result == {"threshold":"RangeError","margin":"SyntaxError","receiver":"TypeError","target":"TypeError"}, result)
    browser.evaluate("""(() => {
        globalThis.authority = [];
        const target = document.getElementById('target');
        const observerA = new IntersectionObserver(() => {
            authority.push('A');
            const records = observerB.takeRecords();
            authority.push(records.length === 1 && records[0].target === target ? 'took-B' : 'missing-B');
            observerB.disconnect();
            observerA.disconnect();
        });
        const observerB = new IntersectionObserver(() => authority.push('wrong-B'));
        observerA.observe(target);
        observerB.observe(target);
    })()""")
    observed = evaluate_when(browser, "JSON.stringify(authority.length >= 2 ? authority : null)")
    require(observed == ["A", "took-B"], observed)

    rook_tool(browser, "load", html="""
        <div id="unsupported" style="display:table-cell">Unsupported standalone table cell</div>
        <div id="recover">Recover</div>
    """)
    browser.evaluate("""
        (() => {
            const target = document.getElementById('recover');
            new IntersectionObserver(([entry]) => {
                if (entry.isIntersecting) target.dataset.observer = 'ready';
            }).observe(target);
            setTimeout(() => { target.dataset.timer = 'ready'; }, 60);
        })()
    """)
    require(rook_tool(browser, "wait", selector="#recover[data-timer]", timeout_ms=1500)["condition_met"],
            "Unsupported layout interrupted unrelated DOM jobs")
    require(json_value(browser, "document.getElementById('recover').dataset.observer ?? null") is None,
            "Observer reported geometry for unsupported layout")
    browser.evaluate("document.getElementById('unsupported').remove()")
    require(rook_tool(browser, "wait", selector="#recover[data-observer]", timeout_ms=1500)["condition_met"],
            "Observer did not recover after a layout change")

    rook_tool(browser, "load", html='<div id="target" style="width:40px;height:40px">Observed</div>')
    reply = browser.client.call("tools/call", {"name": "rook_evaluate", "arguments": {
        "session": browser.session, "source": """(() => {
          const target = document.getElementById('target');
          for (let i = 0; i < 129; i++) new IntersectionObserver(() => {}).observe(target);
        })()""",
    }})["result"]
    require(reply["isError"], reply)
    failed = json.loads(reply["content"][0]["text"])["page"]
    require(not failed["realm_valid"] and "IntersectionObserver target budget exceeded" in failed["error"], failed)
    rook_tool(browser, "load", html='<div id="fresh" style="width:20px;height:20px">Fresh</div>')
    browser.evaluate("""
        new IntersectionObserver(([entry]) => {
            if (entry.isIntersecting) entry.target.dataset.ready = 'yes';
        }).observe(document.getElementById('fresh'));
    """)
    require(rook_tool(browser, "wait", selector="#fresh[data-ready]", timeout_ms=1500)["condition_met"],
            "Fresh realm did not regain its observer allowance")
    return {
        "invalid_options": result, "queue": observed, "unsupported_layout_recovered": True,
        "quota_recovered": True,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/intersection-observer.json"))
    args = parser.parse_args()
    before = inputs(args.rook)
    fixtures = Fixtures()
    rows = []
    cleanup = {}
    authority = None
    error = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                for trial in range(2):
                    rows.append(workflow(browser, f"{fixtures.origin}/{FIXTURE}?trial={trial}", fixtures))
                if engine == "rook":
                    authority = rook_authority(browser)
            finally:
                cleanup[engine] = browser.close()
    except Exception as failure:
        error = repr(failure)
    finally:
        fixtures.close()

    unchanged = before == inputs(args.rook)
    counts = {engine: fixtures.counts(engine) for engine in cleanup}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({
        "scope": "Owned HTTP viewport and nested-root intersections, lazy image loading and native AI controls.",
        **before, "inputs_unchanged": unchanged, "results": rows, "rook_authority": authority,
        "cleanup": cleanup, "complete_transfers": counts, "fatal_error": error,
    }, indent=2) + "\n")
    require(unchanged and error is None, error or "Reference input drift")
    require(all(row["clean_exit"] for row in cleanup.values()), cleanup)
    require(all(counts[engine].get("/" + FIXTURE) == counts[engine].get(IMAGE) == 2
                for engine in cleanup), counts)
    print("6 shared IntersectionObserver workflows and native Rook authority/recovery passed")


if __name__ == "__main__":
    main()
