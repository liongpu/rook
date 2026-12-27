#!/usr/bin/env python3
"""Verify warm driver rejects wrong output/timeouts and reaps owned bad peers."""
import copy
import datetime
import functools
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import sys
import threading
sys.dont_write_bytecode = True
from benchmark_warm_browsers import WarmFixtures, Browser, trial
from mcp_client import McpClient

ROOT = Path(__file__).resolve().parents[1]


def main():
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release/rook').resolve()
    paths = [Path(__file__),ROOT/'scripts/benchmark_warm_browsers.py',ROOT/'scripts/mcp_client.py',ROOT/'scripts/tree_cpu.py',ROOT/'benchmarks/warm-workflows.json']
    def inputs(): return {'harness_sha256':{str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},'executables_sha256':{n:hashlib.sha256((binary.parent/n).read_bytes()).hexdigest() for n in ['rook','rook-worker']}}
    before = inputs(); rows = []
    def check(name, actual):
        rows.append({'name':name,'correct':bool(actual)})
        assert actual, rows[-1]
    contract = json.loads((ROOT/'benchmarks/warm-workflows.json').read_text())
    contract['wait_timeout_ms'] = 20
    fixtures=WarmFixtures(contract);origin=fixtures.origin
    browser = Browser('rook',binary,origin,contract,[fixtures.other])
    try:
        profile = copy.deepcopy(contract['profiles'][2])
        bad = copy.deepcopy(profile);bad['expected']['text'] = 'Wrong golden output'
        result = trial(browser,bad,origin,'timing',0)
        check('wrong-output-cannot-pass',not result['correct'] and result['status']=='semantic_mismatch')
        check('wrong-output-diagnostic-kept',result['failed_check']['name']=='final snapshot contains expected text' and result['failed_check']['expected'] is True)
        bad = copy.deepcopy(profile);bad['ready_selector']='#never-present'
        result = trial(browser,bad,origin,'timing',1)
        check('readiness-timeout-cannot-pass',not result['correct'] and result['status']=='semantic_mismatch' and result['failed_check']['name']=='readiness predicate')
        check('failed-workflow-keeps-elapsed-and-wire',result['elapsed_ms']>0 and result['response_bytes']>0 and len(result['rpc'])>0)
        result = trial(browser,profile,origin,'timing',2)
        check('next-workflow-recovers-via-navigation',result['correct'])
        check('persistent-cpu-tree-coverage',result['cpu_tree_coverage_met'] and len(result['cpu_before'])==2)
        result = trial(browser,profile,origin,'memory',3)
        check('independent-memory-track',result['correct'] and result['memory']['coverage_met'] and 'tree_cpu_ms' not in result)
        raster=next(p for p in contract['profiles'] if p['kind']=='images')
        result=trial(browser,raster,origin,'timing',4)
        check('raster-workflow-native-ref-and-decode-correct',result['correct'])
        check('raster-workflow-actual-two-image-transfers',any(sorted(v)==['checker.png','portrait.png'] for v in fixtures.image_records.values()))
        keyboard = next(p for p in contract['profiles'] if p['kind']=='keyboard')
        # Keyboard fixture's 25 ms timer needs the full shared timeout here.
        browser.contract['wait_timeout_ms'] = 1000
        result = trial(browser,keyboard,origin,'timing',4)
        check('keyboard-workflow-correct',result['correct'])
        check('keyboard-native-tool-used',sum(r.get('tool')=='rook_press_key' for r in result['rpc'])==1 and len(result['rpc'])==8)
        editing=next(p for p in contract['profiles'] if p['kind']=='editing')
        result=trial(browser,editing,origin,'timing',5)
        check('selection-typing-workflow-correct',result['correct'])
        check('selection-typing-native-tools-used',sum(r.get('tool') in ['rook_select_text','rook_type_text'] for r in result['rpc'])==2 and len(result['rpc'])==11)
        native=next(p for p in contract['profiles'] if p['kind']=='native-form')
        result=trial(browser,native,origin,'timing',6)
        check('native-form-POST-workflow-correct',result['correct'])
        check('native-form-default-click-used',sum(r.get('tool')=='rook_click' for r in result['rpc'])==1 and len(result['rpc'])==8)
        post=next(p for p in contract['profiles'] if p['kind']=='fetch-post')
        result=trial(browser,post,origin,'timing',7)
        check('actual-cross-origin-POST-and-preflight-cache',result['correct'])
        captured=list(fixtures.capture().values())
        check('POST-server-captures-OPTIONS-POST-POST',len(captured)==1 and [r['method'] for r in captured[0]]==['OPTIONS','POST','POST'])
        module=next(p for p in contract['profiles'] if p['name']=='module-graph-live-bindings')
        check('real-module-graph-native-fill-click',trial(browser,module,origin,'timing',5)['correct'])
        captures=list(fixtures.module_capture().values())
        check('module-server-captures-exact-four-file-diamond',len(captures)==1 and sorted(captures[0])==sorted(['warm-module-main.js','warm-module-store.js','warm-module-format.js','warm-module-shared.js']))
        mapped=next(p for p in contract['profiles'] if p['name']=='import-map-json-sri')
        check('mapped-JSON-SRI-native-workflow',trial(browser,mapped,origin,'timing',9)['correct'])
        captures=list(fixtures.mapped_capture().values())
        check('mapped-server-captures-exact-three-resources',len(captures)==1 and sorted(captures[0])==sorted(['mapped-main.js','mapped-format.js','mapped-config.json']))
        css=next(p for p in contract['profiles'] if p['name']=='css-cascade-inline')
        result=trial(browser,css,origin,'timing',10)
        check('CSS-cascade-native-fill-click-workflow',result['correct'])
        check('CSS-workflow-has-native-actions-and-common-eight-RPCs',sum(r.get('tool')=='rook_fill' for r in result['rpc'])==1 and sum(r.get('tool')=='rook_click' for r in result['rpc'])==1 and len(result['rpc'])==8)
        sheet=next(p for p in contract['profiles'] if p['name']=='external-css-import')
        result=trial(browser,sheet,origin,'timing',11)
        check('external-CSS-native-eight-RPC-workflow',result['correct'] and len(result['rpc'])==8 and sum(r.get('tool') in ['rook_fill','rook_click'] for r in result['rpc'])==2)
        captures=list(fixtures.sheet_capture().values())
        check('stylesheet-server-captures-exact-two-file-import-graph',len(captures)==1 and sorted(captures[0])==['external-main.css','external-theme.css'])
        font=next(p for p in contract['profiles'] if p['name']=='font-shorthand-cascade')
        result=trial(browser,font,origin,'timing',12)
        check('font-shorthand-cascade-native-workflow',result['correct'])
        check('font-workflow-native-fill-click-and-eight-RPCs',sum(r.get('tool') in ['rook_fill','rook_click'] for r in result['rpc'])==2 and len(result['rpc'])==8)
        geometry=next(p for p in contract['profiles'] if p['name']=='normal-flow-geometry')
        result=trial(browser,geometry,origin,'timing',13)
        check('native-normal-flow-geometry-workflow',result['correct'])
        check('geometry-workflow-native-actions-and-eight-RPCs',sum(r.get('tool') in ['rook_fill','rook_click'] for r in result['rpc'])==2 and len(result['rpc'])==8)
        atomic=next(p for p in contract['profiles'] if p['name']=='atomic-inline-geometry')
        result=trial(browser,atomic,origin,'timing',14)
        check('native-atomic-inline-geometry-workflow',result['correct'])
        check('atomic-workflow-native-actions-and-eight-RPCs',sum(r.get('tool') in ['rook_fill','rook_click'] for r in result['rpc'])==2 and len(result['rpc'])==8)
        flex=next(p for p in contract['profiles'] if p['name']=='flex-geometry')
        result=trial(browser,flex,origin,'timing',15)
        check('native-flex-geometry-workflow',result['correct'])
        check('flex-workflow-native-actions-and-eight-RPCs',sum(r.get('tool') in ['rook_fill','rook_click'] for r in result['rpc'])==2 and len(result['rpc'])==8)
    finally:
        browser.close();fixtures.close()
    # A deliberately broken owned MCP peer emits only part of a frame. The
    # bounded reader must not hang the caller, and abort must terminate/reap it.
    code='import sys,threading;sys.stdin.readline();sys.stdout.write("{");sys.stdout.flush();threading.Event().wait(30)'
    peer=McpClient([sys.executable,'-c',code]);timed_out=False
    try:
        try: peer.call('ping',timeout=.05)
        except TimeoutError: timed_out=True
        check('partial-frame-peer-request-deadline',timed_out)
    finally: peer.abort()
    check('partial-frame-peer-killed-and-reaped',peer.proc.poll() is not None and all(not r.is_alive() for r in peer.readers))
    assert before == inputs()
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned warm measurement driver rejects wrong goldens/readiness failure and explicitly terminates/reaps a partial-frame peer; independent CPU/memory paths; not browser performance evidence',**before,'inputs_unchanged':True,'results':rows}
    (ROOT/'reports/latest/warm-harness-checks.json').write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(rows)} warm measurement-driver checks passed')


if __name__=='__main__':main()
