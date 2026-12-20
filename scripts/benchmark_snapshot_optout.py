#!/usr/bin/env python3
"""Measure the optional Rook MCP snapshot with equal workflow results."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
from statistics import median
import sys
import time

sys.dont_write_bytecode = True

from benchmark_browsers import percentile, probe_memory_sampler
from benchmark_reference_browsers import trial
from checkpoint import frozen
from reference_browser import ReferenceBrowser
from reference_inputs import CONFIG, Fixtures, require

ROOT = Path(__file__).resolve().parents[1]
MODES = ('default', 'result_only')
TASK_NAMES = {
    'static-extract', 'create-query-150-nodes', 'fill-click-events',
    'external-blocking-defer', 'normal-flow-geometry', 'clone-live-native-state',
}
TIMING_TRIALS = 30
MEMORY_TRIALS = 5
THROUGHPUT_BATCHES = 5
BATCH_SIZE = 10


def summarize(rows, batches):
    timing = [row for row in rows if row['track'] == 'timing' and row['correct']]
    elapsed = [row['elapsed_ms'] for row in timing]
    cpu = [row['tree_cpu_ms'] for row in timing if row.get('cpu_coverage')]
    rss = [row['memory']['sampled_peak_tree_rss_bytes'] for row in rows
           if row['correct'] and row.get('memory', {}).get('coverage_met')]
    throughput = [len(batch['samples']) * 1000 / batch['elapsed_ms'] for batch in batches
                  if all(row['correct'] for row in batch['samples'])]
    workflow_rows = rows + [row for batch in batches for row in batch['samples']]
    return dict(
        correct_workflows=sum(row['correct'] for row in workflow_rows),
        total_workflows=len(workflow_rows),
        p50_ms=median(elapsed) if len(elapsed) == TIMING_TRIALS else None,
        p95_ms=percentile(elapsed, .95) if len(elapsed) == TIMING_TRIALS else None,
        median_tree_cpu_ms=median(cpu) if len(cpu) == TIMING_TRIALS else None,
        median_sampled_peak_tree_rss_bytes=median(rss) if len(rss) == MEMORY_TRIALS else None,
        median_serial_workflows_per_s=median(throughput) if len(throughput) == THROUGHPUT_BATCHES else None,
        median_request_bytes=median(row['request_bytes'] for row in timing) if len(timing) == TIMING_TRIALS else None,
        median_response_bytes=median(row['response_bytes'] for row in timing) if len(timing) == TIMING_TRIALS else None,
        cpu_coverage=len(cpu), rss_coverage=len(rss),
    )


def measure_task(binary, task, resources, task_index):
    warmups = {}
    rows = {mode: [] for mode in MODES}
    batches = {mode: [] for mode in MODES}
    cleanup = {}
    browsers = {}

    def close_browser(mode, browser):
        cleanup[mode] = browser.close()

    def measure(mode, track, index):
        fixtures, browser = browsers[mode]
        return trial(browser, task, fixtures.origin, track, index, fixtures, resources)

    with ExitStack() as stack:
        startup_order = MODES if task_index % 2 == 0 else MODES[::-1]
        for mode in startup_order:
            fixtures = Fixtures()
            stack.callback(fixtures.close)
            browser = ReferenceBrowser('rook', binary, fixtures.origin, capture_snapshot=mode == 'default')
            stack.callback(close_browser, mode, browser)
            browsers[mode] = fixtures, browser
            warmups[mode] = measure(mode, 'warmup', 0)

        for track, count in (('timing', TIMING_TRIALS), ('memory', MEMORY_TRIALS),
                             ('throughput', THROUGHPUT_BATCHES)):
            for index in range(count):
                order = startup_order if index % 2 == 0 else startup_order[::-1]
                for mode in order:
                    if track != 'throughput':
                        rows[mode].append(measure(mode, track, index))
                    else:
                        start = time.perf_counter_ns()
                        samples = [measure(mode, track, item) for item in range(BATCH_SIZE)]
                        elapsed_ms = (time.perf_counter_ns() - start) / 1e6
                        batches[mode].append(dict(batch=index, elapsed_ms=elapsed_ms, samples=samples))
        http = {mode: fixtures.counts('rook') for mode, (fixtures, _) in browsers.items()}

    summary = {mode: summarize(rows[mode], batches[mode]) for mode in MODES}
    expected_count = TIMING_TRIALS + MEMORY_TRIALS + THROUGHPUT_BATCHES * BATCH_SIZE
    valid = all(
        warmups[mode]['correct'] and cleanup[mode]['clean_exit']
        and summary[mode]['correct_workflows'] == summary[mode]['total_workflows'] == expected_count
        and all(http[mode].get('/' + path, 0) >= expected_count + 1 for path in resources)
        for mode in MODES
    )
    return dict(task=task, required_resources=resources, summary=summary, warmups=warmups,
                trials=rows, throughput_batches=batches, cleanup=cleanup, successful_http_bodies=http,
                comparable=valid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binary = args.rook.resolve()
    tasks = [task for task in json.loads((ROOT / 'benchmarks/tasks.json').read_text())
             if task['name'] in TASK_NAMES]
    require({task['name'] for task in tasks} == TASK_NAMES, 'A paired task is missing')
    graph = json.loads((ROOT / 'benchmarks/reference-task-resources.json').read_text())['tasks']

    def pins():
        return dict(source_files_sha256=frozen(), executables_sha256={
            part: hashlib.sha256(binary.with_name(part).read_bytes()).hexdigest()
            for part in ('rook', 'rook-worker')
        })

    before = pins()
    host_load = os.getloadavg()
    sampler = probe_memory_sampler()
    require(sampler['verified'], 'Process tree RSS sampler probe failed')
    results = []
    failure = None
    try:
        for index, task in enumerate(tasks):
            result = measure_task(binary, task, graph[task['name']], index)
            results.append(result)
            print(task['name'], 'comparable' if result['comparable'] else 'failed comparison gate', flush=True)
    except Exception as error:
        failure = repr(error)

    unchanged = before == pins()
    report = dict(
        generated_utc=datetime.now(timezone.utc).isoformat(), host=platform.platform(),
        load_averages={'before': host_load, 'after': os.getloadavg()},
        scope='Warm public MCP navigate and evaluate on the same executable pair, with fresh documents, '
              'equal checked workflow results, and alternating snapshot default and result-only modes.',
        viewport=CONFIG, settings=dict(timing=TIMING_TRIALS, memory=MEMORY_TRIALS,
                                       throughput_batches=THROUGHPUT_BATCHES, batch_size=BATCH_SIZE),
        host_notes='CPU coverage and sampled tree RSS use separate runs. RSS sums discovered process '
                   'RSS and can count shared pages twice. Host load was not isolated.',
        **before, inputs_unchanged=unchanged, memory_sampler=sampler, results=results, error=failure,
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    require(unchanged and failure is None and all(row['comparable'] for row in results),
            'Paired benchmark failed, see retained report')


if __name__ == '__main__':
    main()
