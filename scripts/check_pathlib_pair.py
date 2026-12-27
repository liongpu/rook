#!/usr/bin/env python3
"""Compare two Rook distributions under the same bounded replay load."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time

sys.dont_write_bytecode = True

import check_pathlib_load as replay
from mcp_client import McpClient
from tree_cpu import collect, delta


def pairs(binaries, data, batches, load, report):
    # Keep both brokers open. Change who goes first at every position, and
    # reverse each position on the next batch. Never retry a failed page.
    for batch in range(batches):
        with replay.pressure(load) as jobs, replay.fixture(data) as (origin, requests):
            clients = {}
            with ExitStack() as stack:
                for name, binary in binaries.items():
                    clients[name] = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
                    stack.callback(clients[name].close, strict=False)
                    clients[name].initialize()
                start = time.monotonic()
                before = [collect(job.pid) for job in jobs]
                for position, variant in enumerate(replay.ORDER):
                    order = list(binaries)
                    if (batch + position + report['reverse']) % 2:
                        order.reverse()
                    for engine in order:
                        row = dict(engine=engine, batch=batch, position=position, variant=variant, ok=False)
                        report['rows'].append(row)
                        replay.run_one(clients[engine], origin, requests, variant, row)
                used = sum(delta(old, collect(job.pid)) for old, job in zip(before, jobs))
                report['load_cpu_cores'].append(used / 1000 / (time.monotonic() - start))
            report['exits'].extend(c.proc.returncode for c in clients.values())


def validate(report, batches):
    replay.require(report['inputs_unchanged'], 'Input drift')
    replay.require(report['exits'] == [0] * (2 * batches), 'Incomplete broker cleanup')
    pressure = report['load_cpu_cores']
    replay.require(len(pressure) == batches and (not report['load'] or min(pressure) > 0),
                   'Missing CPU pressure observations')
    expected = [(batch, position, variant)
                for batch in range(batches) for position, variant in enumerate(replay.ORDER)]
    replay.require(len(report['rows']) == 2 * len(expected), 'Incomplete paired replay')
    for engine in ('raw', 'signed'):
        rows = [x for x in report['rows'] if x['engine'] == engine]
        replay.require([(x['batch'], x['position'], x['variant']) for x in rows] == expected,
                       f'Wrong workload for {engine}')
        replay.require(all(x['ok'] and not x.get('error') and not x.get('verification_error')
                           and x['tree_cpu_ms'] > 0 and x['wall_ms'] > 0 for x in rows),
                       f'Failed navigation or verification for {engine}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('raw', type=Path)
    parser.add_argument('signed', type=Path)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument('--assets', type=Path)
    source.add_argument('--fetch', action='store_true')
    parser.add_argument('--load', type=int, default=0)
    parser.add_argument('--reverse', action='store_true', help='Start with the signed version')
    parser.add_argument('--batches', type=int, default=17)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    replay.require(0 <= args.load <= min(32, os.cpu_count() or 1) and 1 <= args.batches <= 17,
                   'Invalid load or batch count')
    binaries = dict(raw=args.raw.resolve(strict=True), signed=args.signed.resolve(strict=True))
    replay.require(not binaries['raw'].samefile(binaries['signed']), 'Use two distinct broker files')
    files = (Path(__file__), Path(replay.__file__), replay.MANIFEST,
             replay.ROOT/'scripts/tree_cpu.py', replay.ROOT/'scripts/mcp_client.py')

    def pins():
        return {**{name: {p.name: sha256(p.read_bytes()).hexdigest()
                          for p in (path, path.with_name('rook-worker'))}
                   for name, path in binaries.items()},
                **{p.name: sha256(p.read_bytes()).hexdigest() for p in files}}

    with TemporaryDirectory() as tmp:
        data = replay.load_assets(args.assets or Path(tmp), args.fetch)
    report = dict(created_utc=datetime.now(timezone.utc).isoformat(), load=args.load,
                  host_cpus=os.cpu_count(), reverse=args.reverse, pins=pins(), rows=[], exits=[], load_cpu_cores=[],
                  served_sha256={k: sha256(v).hexdigest() for k, v in data.items()})
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open('x') as out:
        try:
            pairs(binaries, data, args.batches, args.load, report)
        finally:
            report['inputs_unchanged'] = report['pins'] == pins()
            report['totals'] = {}
            for engine in binaries:
                rows = [x for x in report['rows'] if x['engine'] == engine]
                by_stage = replay.deadline_counts(rows)
                report['totals'][engine] = dict(
                    passed=sum(x['ok'] for x in rows),
                    deadline_by_stage=by_stage, deadlines=sum(by_stage.values()))
            json.dump(report, out, indent=2)
            out.write('\n')
            print(report['totals'], flush=True)
    validate(report, args.batches)


if __name__ == '__main__':
    main()
