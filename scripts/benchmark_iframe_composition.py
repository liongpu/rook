#!/usr/bin/env python3
"""Paired warm screenshot measurements for an owned page with two iframes."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import platform
import subprocess
import sys
import time

sys.dont_write_bytecode = True

from benchmark_browsers import probe_memory_sampler
from benchmark_iframe_session import OBSCURA_SHA256
from benchmark_reference_browsers import ENGINES, summarize, trial
from benchmark_warm_browsers import Browser
from check_iframe_composition import EXPECTED, fixture, samples
from check_iframe_reflow import NARROW, STATE, WIDE, child_expression, fixture as responsive_fixture, reference_viewport
from check_session_open import ref, require
from check_svg_paint import capture
from checkpoint import frozen
from mcp_client import McpClient
from reference_browser import ReferenceBrowser

ROOT = Path(__file__).resolve().parents[1]
WIDTH, HEIGHT = 320, 180
SETTINGS = dict(timing_trials=30, memory_trials=5, throughput_batches=5, batch_size=10)
PIXELS_TASK = {'name': 'warm-composed-iframe-capture'}
REFLOW_TASK = {'name': 'attached-iframe-responsive-layout'}
OBSERVE_REFLOW = f'''[{STATE},win.resizeEvents.length,win.mediaEvents.length,
    win.resizeEvents.at(-1),win.mediaEvents.at(-1)]'''


def prepare(browser, origin):
    browser.navigate(origin + '/parent')
    if browser.engine == 'rook':
        parent = browser.rook_page_call('rook_set_viewport', width=WIDTH, height=HEIGHT)
        for name in ('target', 'peer'):
            browser.rook_page_call('rook_open_frame', ref=ref(parent, name))
    elif browser.engine == 'chrome':
        browser.client.call('Emulation.setDeviceMetricsOverride',
                            dict(width=WIDTH, height=HEIGHT, deviceScaleFactor=1, mobile=False), browser.session)
    else:
        browser.client.call('browsingContext.setViewport', dict(
            context=browser.client.context, viewport=dict(width=WIDTH, height=HEIGHT), devicePixelRatio=1))
    actual = json.loads(browser.evaluate('JSON.stringify([innerWidth, innerHeight, devicePixelRatio])'))
    require(actual == [WIDTH, HEIGHT, 1], (browser.engine, actual))
    raw, meta = capture(browser, width=WIDTH, height=HEIGHT)
    require(samples(raw, meta) == EXPECTED, f'{browser.engine} fixture pixels differ')
    return sha256(raw).hexdigest()


class ResponsiveFrame:
    def __init__(self, browser, origin):
        self.browser = browser
        self.steps = 0
        self.child = None
        if browser.engine == 'rook':
            browser.navigate(origin + '/parent')
            parent = browser.rook_page_call('rook_set_viewport', width=320, height=200)
            self.child = browser.rook_page_call('rook_open_frame', ref=ref(parent, 'target'))['session']
        else:
            reference_viewport(browser, 320)
            browser.navigate(origin + '/parent')
        require(self.observe() == [NARROW, 0, 0, None, None], 'Unexpected starting iframe viewport or event state')

    def observe(self):
        source = child_expression(OBSERVE_REFLOW, parent=self.child is None)
        if self.child is None:
            return json.loads(self.browser.evaluate(source))
        raw = self.browser.client.tool('rook_evaluate',
                                       dict(session=self.child, source=source, capture_snapshot=False))
        return json.loads(json.loads(raw)['page']['result'])

    def measure(self):
        self.steps += 1
        wide = self.steps % 2 == 1
        width, child_width, layout = (480, 240, WIDE) if wide else (320, 160, NARROW)
        if self.child is None:
            reference_viewport(self.browser, width)
        else:
            self.browser.rook_page_call('rook_set_viewport', width=width, height=200)
        expected = [layout, self.steps, self.steps, [child_width, 96], wide]
        deadline = time.monotonic() + 2
        actual = self.observe()
        while actual != expected and time.monotonic() < deadline:
            time.sleep(.001)
            actual = self.observe()
        return dict(correct=actual == expected, actual=actual, expected=expected,
                    status='completed' if actual == expected else 'responsive_layout_mismatch')


def obscura_reflow(binary):
    requests = []
    with responsive_fixture(requests) as origin:
        browser = Browser('obscura', binary, origin, {})
        try:
            browser.navigate(origin + '/parent')
            seen = []
            for width in (160, 240):
                source = f'JSON.stringify(document.querySelector("iframe").style.width="{width}px")'
                browser.evaluate(source)
                seen.append(browser.evaluate(child_expression(OBSERVE_REFLOW, parent=True)))
            return dict(expected=[NARROW, WIDE], observations=seen,
                        shared_layout=[value[0] for value in seen] == [NARROW, WIDE], requests=requests)
        finally:
            browser.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--obscura', type=Path, default=ROOT/'target/obscura-baseline/obscura')
    parser.add_argument('--workflow', choices=('screenshot', 'reflow'), default='screenshot')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binary, obscura = args.rook.resolve(), args.obscura.resolve()
    reflow = args.workflow == 'reflow'
    task = REFLOW_TASK if reflow else PIXELS_TASK

    def pins():
        return dict(source=frozen(), binaries={
            path.name: sha256(path.read_bytes()).hexdigest()
            for path in (binary, binary.with_name('rook-worker'), obscura)
        })

    before = pins()
    require(before['binaries'].get('obscura') == OBSCURA_SHA256, 'Obscura v0.2.9 pin mismatch')
    with ExitStack() as stack:
        client = McpClient([obscura, 'mcp'])
        stack.callback(client.close)
        catalog = client.initialize()
        tools = sorted(t['name'] for t in catalog['tools'])
        visual_tools = [name for name in tools if 'screenshot' in name or 'pixel' in name]
        require(not visual_tools, 'The pinned Obscura tool catalog unexpectedly changed')
    memory_probe = probe_memory_sampler()
    require(memory_probe['verified'], 'Memory sampler did not discover a delayed descendant')
    results, batches, cleanup, warmups = [], [], [], []
    origins, browsers, goldens, requests, metadata, responsive = {}, {}, {}, {}, {}, {}
    obscura_layout = obscura_reflow(obscura) if reflow else None

    def close(engine, browser):
        cleanup.append(dict(engine=engine, task=task['name'], **browser.close()))

    def measure(engine, track, index):
        def screenshot(browser, _, _origin):
            data, _meta = capture(browser, width=WIDTH, height=HEIGHT)
            digest = sha256(data).hexdigest()
            correct = digest == goldens[engine]
            return dict(correct=correct, png_sha256=digest, png_bytes=len(data),
                        status='completed' if correct else 'pixel_contract_mismatch')

        def resize(_browser, _task, _origin):
            return responsive[engine].measure()

        return trial(browsers[engine], task, origins[engine], track, index,
                     workflow_fn=resize if reflow else screenshot,
                     memory_minimum=(3 if reflow else 4) if engine == 'rook' else 2)

    with ExitStack() as stack:
        for engine in ENGINES:
            requests[engine] = []
            server = responsive_fixture if reflow else fixture
            origins[engine] = stack.enter_context(server(requests[engine]))
            browser = ReferenceBrowser(engine, binary, origins[engine], automatic_frames=False)
            browsers[engine] = browser
            stack.callback(close, engine, browser)
            metadata[engine] = browser.metadata
            if reflow:
                responsive[engine] = ResponsiveFrame(browser, origins[engine])
            else:
                goldens[engine] = prepare(browser, origins[engine])
        for engine in ENGINES:
            warmups.append(measure(engine, 'warmup', 0))
        for track, count in (('timing', SETTINGS['timing_trials']), ('memory', SETTINGS['memory_trials']),
                             ('throughput', SETTINGS['throughput_batches'])):
            for index in range(count):
                order = ENGINES[index % len(ENGINES):] + ENGINES[:index % len(ENGINES)]
                for engine in order:
                    if track != 'throughput':
                        results.append(measure(engine, track, index))
                        continue
                    started = time.perf_counter_ns()
                    entries = [measure(engine, track, index*SETTINGS['batch_size'] + n)
                               for n in range(SETTINGS['batch_size'])]
                    elapsed = (time.perf_counter_ns() - started) / 1e9
                    batches.append(dict(engine=engine, task=task['name'], correct=all(s['correct'] for s in entries),
                                        workflows_per_second=len(entries)/elapsed, samples=entries))
            print(f'{track} track completed', flush=True)

    unchanged = pins() == before
    summary, eligibility = summarize([task], results, batches, cleanup, SETTINGS, unchanged, warmups)
    scope = ('Warm parent viewport alternates 320x200 and 480x200 after attaching an owned iframe. '
             'The timer stops after matching child viewport, responsive geometry, resize and media-change events.'
             if reflow else
             'Warm 320x180 viewport PNG capture and full readback with two owned HTML frames. '
             'Probe pixels checked before timing; retained PNGs checked against each engine’s verified digest.')
    record = dict(generated_utc=datetime.now(timezone.utc).isoformat(), host=platform.platform(),
                  commit=subprocess.check_output(['git','rev-parse','HEAD'], cwd=ROOT, text=True).strip(),
                  inputs_unchanged=unchanged, inputs=before, goldens=goldens, metadata=metadata, settings=SETTINGS,
                  requests=requests, memory_probe=memory_probe, summary=summary, eligibility=eligibility,
                  results=results, batches=batches, cleanup=cleanup, warmups=warmups,
                  obscura=dict(server=catalog['initialize']['serverInfo'], tools=tools, visual_tools=visual_tools,
                               untimed_reflow_capability=obscura_layout),
                  scope=scope + ' The timer includes controller transport and output verification. '
                        'Fixture and driver usage excluded from engine tree CPU/RSS. RSS is sampled.')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(record, indent=2) + '\n')
    require(unchanged and all(eligibility[task['name']].values()), 'Incomplete iframe benchmark; see recorded evidence')
    print({row['engine']: row['correct_workflows'] for row in summary})


if __name__ == '__main__':
    main()
