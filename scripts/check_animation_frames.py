#!/usr/bin/env python3
"""Check window animation frames with real HTTP pages and native AI controls."""
import argparse
import json
import math
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "animation-frames.html"
EXPECTED = {
    "order": ["first", "microtask", "throwing", "second", "next-frame"],
    "sharedTimestamp": True,
    "nondecreasingTimestamp": True,
    "monotonicClock": True,
    "timeOriginStable": True,
    "clockType": True,
    "rejectsInvalid": [True, True, True],
}


def evaluate_when(browser, source):
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        value = json.loads(browser.evaluate(source))
        if value is not None:
            return value
        time.sleep(0.01)
    raise TimeoutError(f"{browser.engine} did not finish its animation callbacks")


def rook_tool(browser, method, **arguments):
    return json.loads(browser.client.tool(
        "rook_" + method, {"session": browser.session, **arguments},
    ))


def check_fixture(browser, url):
    browser.navigate(url)
    observed = evaluate_when(browser, "JSON.stringify(globalThis.frameResult ?? null)")
    require(observed == EXPECTED, (browser.engine, observed, EXPECTED))
    times = json.loads(browser.evaluate("JSON.stringify(globalThis.frameTimes)"))
    require(len(times) == 4 and all(math.isfinite(value) and value >= 0 for value in times), times)
    if browser.engine == "rook":
        require(times[0] < times[2] <= times[3], times)
        ready = rook_tool(browser, "wait", selector="#advance[data-ready]", timeout_ms=1500)
        require(ready["condition_met"], ready)
        advance = next(node for node in ready["page"]["snapshot"]["nodes"]
                       if node["attributes"].get("id") == "advance")
        require(rook_tool(browser, "click", ref=advance["ref"])["page"]["ok"], "Native click failed")
        finished = rook_tool(browser, "wait", selector="#advanced", timeout_ms=1500)
        require(finished["condition_met"], finished)
    else:
        browser.evaluate('document.getElementById("advance").click()')
    text = evaluate_when(browser, 'JSON.stringify(document.getElementById("advanced")?.textContent ?? null)')
    require(text == "Advanced", (browser.engine, text))
    return {"engine": browser.engine, "callback_result": observed, "timestamps_ms": times,
            "text_after_click": text, "correct": True}


def check_rook_authority(browser, url):
    browser.navigate(url)
    time.sleep(0.25)
    page = rook_tool(browser, "snapshot")["page"]
    require("Ready" in page["snapshot"]["text"], page)
    require(any("owned frame callback test" in warning for warning in page["warnings"]), page)

    # Poison page-visible intrinsics while a callback is pending. Delivery
    # operates on the original private map and callable.
    browser.evaluate("""
        globalThis.originalMapGet = Map.prototype.get;
        globalThis.originalMapDelete = Map.prototype.delete;
        requestAnimationFrame(() => {
            globalThis.privateCallback = "completed";
            Map.prototype.get = originalMapGet;
            Map.prototype.delete = originalMapDelete;
        });
        Map.prototype.get = Map.prototype.delete = () => { throw new Error("poisoned Map"); };
        "armed"
    """)
    require(evaluate_when(browser, "JSON.stringify(globalThis.privateCallback ?? null)") == "completed",
            "Animation delivery used page-overridable Map methods")

    response = browser.client.call("tools/call", {"name": "rook_evaluate", "arguments": {
        "session": browser.session, "source": """
        for (let i = 0; i < 129; i++) requestAnimationFrame(() => {});
        "must not finish"
    """}})["result"]
    require(response["isError"], response)
    failed = json.loads(response["content"][0]["text"])["page"]
    require(not failed["ok"] and not failed["realm_valid"]
            and "animation frame allocation budget exceeded" in failed["error"], failed)
    browser.navigate(url + "?fresh")
    require(browser.evaluate("typeof privateCallback") == "undefined", "A fresh realm retained page state")
    require(evaluate_when(browser, "JSON.stringify(globalThis.frameResult ?? null)") == EXPECTED,
            "A fresh realm could not schedule animation frames after quota retirement")
    return {"idle": True, "callback_error": True, "pristine_intrinsics": True,
            "bounded_frame_queue": True, "quota_recovery": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, default=Path("reports/latest/animation-frames.json"))
    args = parser.parse_args()
    before = inputs(args.rook)
    fixtures = Fixtures()
    url = fixtures.origin + "/" + FIXTURE
    rows = []
    cleanup = {}
    authority = None
    error = None
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            try:
                for trial in range(3):
                    rows.append(check_fixture(browser, url + f"?trial={trial}"))
                if engine == "rook":
                    authority = check_rook_authority(browser, url)
            finally:
                cleanup[engine] = browser.close()
    except Exception as failure:
        error = repr(failure)
    finally:
        fixtures.close()

    unchanged = inputs(args.rook) == before
    counts = {engine: fixtures.counts(engine).get("/" + FIXTURE) for engine in cleanup}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({
        "scope": "Owned HTTP animation frame semantics in three browsers and native Rook AI controls.",
        **before, "inputs_unchanged": unchanged, "results": rows, "rook_authority": authority,
        "cleanup": cleanup, "http_requests": fixtures.requests, "complete_transfers": counts,
        "fatal_error": error,
    }, indent=2) + "\n")
    require(unchanged, "Reference input drift")
    require(error is None, error)
    require(all(row["clean_exit"] for row in cleanup.values()), cleanup)
    require(counts == {"rook": 5, "chrome": 3, "firefox": 3},
            "Fixture transfers differ from executed trials")
    print("9 three-browser animation frame scenarios and 5 native Rook authority checks passed")


if __name__ == "__main__":
    main()
