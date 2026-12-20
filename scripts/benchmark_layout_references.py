#!/usr/bin/env python3
"""Measure the cascade, inventory and MutationObserver fixtures with three browser drivers."""
import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True

from benchmark_reference_browsers import ENGINES, probe_memory_sampler, summarize, trial
from benchmark_relational_selectors import (
    CASCADE_ROUTE, CASCADE_WORKFLOW, MUTATION_ROUTE, cascade, cascade_expected,
    fixture, inventory, inventory_expected,
)
from reference_browser import ReferenceBrowser
from reference_inputs import inputs, require

SETTINGS = dict(timing_trials=30, memory_trials=5, throughput_batches=5, batch_size=10)


def profiles():
    for extra in (0, 1536):
        yield (f"cascade-{3+extra}", CASCADE_ROUTE, cascade(extra), CASCADE_WORKFLOW,
               cascade_expected(extra))
    for name, observe in (("inventory", False), ("observer", True)):
        for extra in (0, 192):
            yield (f"{name}-{3 + extra}", MUTATION_ROUTE, inventory(extra, observe),
                   "JSON.stringify([globalThis.inventoryChanges ?? null, document.querySelectorAll('[data-stock=ready]').length])",
                   inventory_expected(extra))


def measure(binary, report, profile, index):
    name, route, body, source, expected = profile
    task = dict(name=name, expected=expected, route=route, fixture_sha256=sha256(body).hexdigest(),
                source=source)
    report["tasks"].append(task)
    requests, browsers = [], {}

    def workflow(browser, task, origin):
        start = len(requests)
        browser.navigate(origin + task["route"])
        actual = json.loads(browser.evaluate(task["source"]))
        transcript = requests[start:]
        ok = actual == task["expected"] and transcript == [["GET", route, 200]]
        return dict(actual=actual, http=transcript, correct=ok,
                    status="completed" if ok else "output_or_http_mismatch")

    def order(offset):
        engines = ENGINES[::-1] if report["reverse"] else ENGINES
        at = (index + offset) % len(engines)
        return engines[at:] + engines[:at]

    with fixture(route, body, requests) as origin:
        def sample(engine, track, number):
            return trial(browsers[engine], task, origin, track, number, workflow_fn=workflow)

        try:
            for engine in order(0):
                browser = ReferenceBrowser(engine, binary, origin, capture_snapshot=False)
                browsers[engine] = browser
                report["warmups"].append(sample(engine, "warmup", 0))
                report["metadata"].append(dict(task=name, engine=engine,
                                               viewport=browser.viewport, version=browser.metadata))
            for track in ("timing", "memory"):
                for n in range(SETTINGS[track + "_trials"]):
                    for engine in order(n):
                        report["rows"].append(sample(engine, track, n))
            for n in range(SETTINGS["throughput_batches"]):
                for engine in order(n):
                    start = time.perf_counter_ns()
                    samples = [sample(engine, "throughput", i) for i in range(SETTINGS["batch_size"])]
                    elapsed = (time.perf_counter_ns() - start) / 1e9
                    ok = all(row["correct"] for row in samples)
                    report["batches"].append(dict(task=name, engine=engine, trial=n, samples=samples,
                                                  correct=ok, workflows_per_second=len(samples)/elapsed if ok else None))
        finally:
            for engine, browser in browsers.items():
                try:
                    result = browser.close()
                except Exception as error:
                    result = dict(clean_exit=False, error=repr(error))
                report["cleanup"].append(dict(engine=engine, task=name, **result))
    print(name, "completed", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rook", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--reverse", action="store_true")
    args = parser.parse_args()
    report = dict(created_utc=datetime.now(timezone.utc).isoformat(), settings=SETTINGS,
                  reverse=args.reverse, pins=inputs(args.rook), tasks=[], rows=[], metadata=[],
                  batches=[], warmups=[], cleanup=[], memory_probe=probe_memory_sampler(),
                  scope="Warm navigation and evaluation on loopback, one fresh document per trial. "
                        "Rook snapshots disabled. Shared outputs and viewport only. "
                        "CPU and sampled RSS include descendants. Shared pages may be counted repeatedly.")
    require(report["memory_probe"]["verified"], "RSS discovery unavailable")
    try:
        tasks = list(profiles())
        for index, profile in enumerate(reversed(tasks) if args.reverse else tasks):
            measure(args.rook, report, profile, index)
    finally:
        report["inputs_unchanged"] = inputs(args.rook) == report["pins"]
        report["summary"], report["eligibility"] = summarize(
            report["tasks"], report["rows"], report["batches"], report["cleanup"],
            SETTINGS, report["inputs_unchanged"], report["warmups"])
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report) + "\n")
    require(all(case["timing"] and case["serial_throughput"] for case in report["eligibility"].values()),
            "Incomplete or unequal reference workflow")


if __name__ == "__main__":
    main()
