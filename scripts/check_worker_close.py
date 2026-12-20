#!/usr/bin/env python3
"""Prove worker descriptor isolation and reaping through the public MCP path."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import psutil

sys.dont_write_bytecode = True

from check_parallel_iframes import EXPECTED, fixtures
from check_session_open import require
from mcp_client import McpClient, McpToolError


def inspect_pipes(broker, workers, sent_fd):
    ids = ','.join(map(str, (broker, *sorted(workers))))
    output = subprocess.check_output(['/usr/sbin/lsof', '-nP', '-F', 'pftn', '-p', ids],
                                     timeout=5, text=True)
    files = {}
    for line in output.splitlines():
        field, value = line[0], line[1:]
        if field == 'p':
            descriptors = files.setdefault(int(value), {})
        elif field == 'f':
            record = descriptors.setdefault(value, {})
        elif field in ('t', 'n'):
            record[field] = value
    require(set(files) == {broker, *workers}, 'Missing owned process descriptor evidence')
    sentinel = files[broker][str(sent_fd)]
    require(sentinel.get('t') == 'PIPE' and sentinel.get('n', '').startswith('->'),
            'Synthetic pipe missing from broker')
    for pid in workers:
        require(all(files[pid].get(str(fd), {}).get('t') == 'PIPE' for fd in range(3)),
                ('Missing worker stdio pipes', pid))
    inherited = [{'pid':pid,'fd':fd} for pid in workers for fd,record in files[pid].items()
                 if record == sentinel]
    return dict(worker_count=len(workers), broker_has_synthetic_writer=True, inherited=inherited)


def check(binary, cycles, report):
    hits = []
    with fixtures(hits, {}) as origin:
        read_fd, write_fd = os.pipe()
        try:
            client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin],
                               pass_fds=(write_fd,))
        except BaseException:
            os.close(read_fd)
            raise
        finally:
            os.close(write_fd)

        def workers():
            process = psutil.Process(client.proc.pid)
            children = process.children()
            require(all(child.name() == 'rook-worker' for child in children),
                    ('Unexpected child process', [child.pid for child in children]))
            return {child.pid for child in children}

        def tool(name, **params):
            return json.loads(client.tool('rook_'+name, params))

        def extract(session):
            result = tool('extract', session=session, selector='#result')['page']['result']
            return json.loads(result)

        try:
            client.initialize()
            parent = tool('session_create')['session']
            initial = tool('load', session=parent, html='<!doctype html><title>Parent</title>')
            require(initial['page']['ok'], 'Parent worker failed to load the owned inline document')
            owner, = workers()
            for index in range(cycles):
                page = tool('navigate', session=parent, url=origin+'/siblings')
                loaded = {child['node']:child['session'] for child in page['iframe_loads']}
                nodes = page['page']['snapshot']['nodes']
                children = {node['attributes']['id']:loaded[node['id']] for node in nodes
                            if node['id'] in loaded}
                require(set(children) == set(EXPECTED), children)
                for name, session in children.items():
                    require(extract(session) == [EXPECTED[name]], (index, name))
                before = workers()
                require(len(before) == 3 and owner in before, (index, before))
                if index == 0:
                    report['descriptors'] = inspect_pipes(client.proc.pid, before, write_fd)
                    require(report['descriptors']['inherited'] == [],
                            ('Synthetic broker pipe inherited by worker', report['descriptors']))
                interval = time.perf_counter_ns()
                tool('session_close', session=children['left'])
                elapsed_ms = (time.perf_counter_ns()-interval)/1e6
                after_left = workers()
                require(len(after_left) == 2 and after_left < before and owner in after_left,
                        (index, before, after_left))
                require(extract(children['right']) == [EXPECTED['right']], ('Surviving sibling', index))
                if index == 0:
                    try:
                        extract(children['left'])
                    except McpToolError as error:
                        require('unknown session' in str(error), error)
                    else:
                        raise RuntimeError('Closed iframe accepted an action')
                tool('session_close', session=children['right'])
                require(workers() == {owner}, ('Right iframe was not reaped', index))
                report['cycles'].append(dict(index=index, close_first_ms=elapsed_ms))
            tool('session_close', session=parent)
            require(workers() == set(), 'Parent worker was not reaped')
            require(len(hits) == 5*cycles and all(hit['cookie'] == '' for hit in hits), hits)
        finally:
            try:
                client.close()
                report['cleanup'] = dict(exit_code=client.proc.returncode, clean_exit=True)
                report['requests'] = hits
            finally:
                os.close(read_fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--cycles', type=int, default=30)
    args = parser.parse_args()
    require(1 <= args.cycles <= 300, 'Cycle count must be 1..300')
    binary = args.rook.resolve()

    def pins():
        return {str(path): sha256(path.read_bytes()).hexdigest()
                for path in (binary, binary.with_name('rook-worker'), Path(__file__).resolve())}

    report = dict(input_sha256=pins(), cycles=[])
    try:
        check(binary, args.cycles, report)
        report['inputs_unchanged'] = report['input_sha256'] == pins()
        require(report['inputs_unchanged'], 'Worker close inputs changed')
    except Exception as error:
        report['fatal_error'] = repr(error)
        raise
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2)+'\n')
    print(f'{len(report["cycles"])} sibling close cycles passed with descriptor isolation')


if __name__ == '__main__':
    main()
