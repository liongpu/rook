#!/usr/bin/env python3
"""Verify the strict build's shared V8 allowance through owned HTTP and MCP."""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time

sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]
MIB = 1024 * 1024
LIMIT = 64 * MIB
WASM_PAGE = 65536
FIXTURE = b'<title>Backing store budget</title><button id="go">Ready</button><p id="status">idle</p>'
REJECTS = '''const rejects = (operation) => {
  try { operation(); return false; } catch (error) { return error instanceof RangeError; }
};'''
# A standard Wasm module that imports env.m and exports (i32) -> i32 memory.grow.
WASM_GROW = [0,97,115,109,1,0,0,0,1,6,1,96,1,127,1,127,
             2,10,1,3,101,110,118,1,109,2,0,0,3,2,1,0,
             7,8,1,4,103,114,111,119,0,0,10,8,1,6,0,32,0,64,0,11]


class FixtureServer(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.requests.append(self.path)
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.send_header('Content-Length', str(len(FIXTURE)))
        self.end_headers()
        self.wfile.write(FIXTURE)


def sha(path):
    with path.open('rb') as file:
        return hashlib.file_digest(file, 'sha256').hexdigest()


def cases(client, origin, check):
    def tool(name, **args):
        return json.loads(client.tool('rook_' + name, args))

    def evaluate(session, source):
        response = tool('evaluate', session=session, source=f'(() => {{ {source} }})()')
        return json.loads(response['page']['result'])

    def navigate(session, path):
        return tool('navigate', session=session, url=origin + path)

    client.initialize()
    a = tool('session_create')['session']
    b = tool('session_create')['session']
    original = navigate(a, '/mixed')
    old_ref = next(node['ref'] for node in original['page']['snapshot']['nodes']
                   if node['attributes'].get('id') == 'go')
    mixed = evaluate(a, REJECTS + f'''
        const m = {MIB}, page = {WASM_PAGE};
        const encoded = new Uint8Array({json.dumps(WASM_GROW)});
        const module = new WebAssembly.Module(encoded);
        encoded.buffer.transfer(0);
        const wasm = new WebAssembly.Memory({{initial:256, maximum:768}});
        const wasmView = wasm.toResizableBuffer();
        const grow = new WebAssembly.Instance(module, {{env:{{m:wasm}}}}).exports.grow;
        const fixed = new ArrayBuffer(16*m);
        const rab = new ArrayBuffer(16*m,{{maxByteLength:32*m}});
        const gsab = new SharedArrayBuffer(16*m,{{maxByteLength:32*m}});
        globalThis.stores = [fixed,rab,gsab,wasm];
        [fixed,rab,gsab,wasm.buffer].forEach((buffer, i) => new Uint8Array(buffer)[0] = i+1);
        const denied = [
          rejects(() => new ArrayBuffer(1)),
          rejects(() => new ArrayBuffer(1,{{maxByteLength:m}})),
          rejects(() => new SharedArrayBuffer(1,{{maxByteLength:m}})),
          rejects(() => new WebAssembly.Memory({{initial:1}})),
          rejects(() => rab.resize(16*m+page)),
          rejects(() => gsab.grow(16*m+page)),
          rejects(() => wasm.grow(1)),
          rejects(() => wasmView.resize(16*m+page)),
          grow(1) === -1,
        ];
        const data = [fixed,rab,gsab,wasm.buffer].map(buffer => new Uint8Array(buffer)[0]);
        rab.resize(8*m);
        gsab.grow(20*m);
        const refund = new ArrayBuffer(4*m);
        stores.push(refund);
        const fullAfterRefund = rejects(() => new ArrayBuffer(1));
        fixed.transfer(0);
        const grew = grow(256);
        return JSON.stringify([denied,data,[gsab.byteLength,new Uint8Array(gsab)[0]],
          refund.byteLength,fullAfterRefund,grew,
          wasm.buffer.byteLength,wasmView.byteLength,new Uint8Array(wasm.buffer)[0],
          rejects(() => new ArrayBuffer(1))]);
    ''')
    check('mixed budget, refunds and Wasm instruction grow', mixed,
          [[True] * 9, [1, 2, 3, 4], [20 * MIB, 3], 4 * MIB, True, 256, 32 * MIB, 32 * MIB, 4, True])

    navigate(b, '/independent')
    independent = evaluate(b, f'''
        globalThis.otherStore = new ArrayBuffer({LIMIT});
        return JSON.stringify([typeof stores, otherStore.byteLength]);
    ''')
    check('independent session allowance', independent, ['undefined', LIMIT])

    navigate(a, '/rounding')
    try:
        tool('click', session=a, ref=old_ref)
    except McpToolError as error:
        check('navigation invalidated previous reference', 'stale or foreign reference' in str(error), True)
    else:
        check('navigation invalidated previous reference', False, True)
    page = os.sysconf('SC_PAGE_SIZE')
    rounding = evaluate(a, REJECTS + f'''
        const page = {page}, limit = {LIMIT};
        const fixed = new ArrayBuffer(limit-page);
        const rab = new ArrayBuffer(1,{{maxByteLength:2*page}});
        const near = new Uint8Array(rab);
        near[0] = 81;
        const full = rejects(() => new ArrayBuffer(1));
        rab.resize(page);
        const nextPageDenied = rejects(() => rab.resize(page+1));
        rab.resize(0);
        const onePage = new ArrayBuffer(page);
        const fullAgain = rejects(() => new ArrayBuffer(1));
        onePage.transfer(0);
        rab.resize(page);
        const zero = new Uint8Array(rab)[0];
        const beforeDetach = rab.byteLength;
        rab.transferToFixedLength(0);
        const reacquired = new ArrayBuffer(page).byteLength;
        return JSON.stringify([typeof stores,fixed.byteLength,full,nextPageDenied,
          fullAgain,beforeDetach,zero,rab.detached,reacquired]);
    ''')
    check('OS page rounding, shrink refund, and zero after regrow', rounding,
          ['undefined', LIMIT - page, True, True, True, page, 0, True, page])

    navigate(a, '/shared-wasm')
    shared = evaluate(a, REJECTS + f'''
        const wasm = new WebAssembly.Memory({{initial:1,maximum:3,shared:true}});
        const fixed = new ArrayBuffer({LIMIT - WASM_PAGE});
        const alias = wasm.buffer;
        const view = wasm.toResizableBuffer();
        const full = [rejects(() => wasm.grow(1)), rejects(() => view.grow({2 * WASM_PAGE}))];
        const marker = new Uint8Array(alias);
        marker[0] = 177;
        fixed.transfer(0);
        view.grow({2 * WASM_PAGE});
        return JSON.stringify([full,wasm.grow(0),wasm.buffer.byteLength,alias.byteLength,
          view.byteLength,new Uint8Array(wasm.buffer)[0]]);
    ''')
    check('shared Wasm growth and alias data', shared,
          [[True, True], 2, 2 * WASM_PAGE, WASM_PAGE, 2 * WASM_PAGE, 177])

    navigate(a, '/idle')
    evaluate(a, f'''
        const kept = [], size = {8 * MIB};
        const publish = value => document.getElementById('status').textContent = value;
        const timer = setInterval(() => {{
          try {{
            kept.push(new ArrayBuffer(size, {{maxByteLength:2*size}}));
            if (kept.length === 12) {{ publish('limit missed'); clearInterval(timer); }}
          }} catch(error) {{
            publish(error.name + ':' + kept.length);
            clearInterval(timer);
          }}
        }}, 25);
        return JSON.stringify('armed');
    ''')
    time.sleep(.6)  # No AI call is outstanding during the timer allocations.
    status = tool('extract', session=a, selector='#status')['page']['result']
    check('idle quota denial preserves the page and MCP connection', json.loads(status), ['RangeError:8'])
    check('other session kept its memory through quota denial', evaluate(b, 'return JSON.stringify(otherStore.byteLength);'), LIMIT)
    tool('session_close', session=a)
    tool('session_close', session=b)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binary = args.rook.resolve()
    sources = [Path(__file__).resolve(), ROOT / 'scripts/mcp_client.py',
               ROOT / 'build/v8-patches/page-backing-store-budget.patch',
               ROOT / 'crates/rook-runtime/src/array_buffer_allocator.cc', binary,
               binary.with_name('rook-worker')]
    pins = {str(path): sha(path) for path in sources}
    attestation = json.loads(subprocess.check_output([str(binary), 'sandbox-check'], timeout=12))
    if not attestation.get('v8_heap_sandbox_enforced'):
        raise RuntimeError('This gate requires the strict V8 heap sandbox build')
    results = []
    failure = None

    def check(name, actual, expected):
        row = dict(name=name, actual=actual, expected=expected, correct=actual == expected)
        results.append(row)
        if not row['correct']:
            raise RuntimeError(row)

    with ThreadingHTTPServer(('127.0.0.1', 0), FixtureServer) as server:
        server.requests = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        origin = f'http://127.0.0.1:{server.server_port}'
        client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
        try:
            cases(client, origin, check)
            client.close()
            check('exact owned HTTP navigation sequence', server.requests,
                  ['/mixed', '/independent', '/rounding', '/shared-wasm', '/idle'])
        except Exception as error:
            failure = error
        finally:
            if client.proc.poll() is None:
                client.abort()
            server.shutdown()
    if {str(path): sha(path) for path in sources} != pins:
        raise RuntimeError('Backing-store test inputs changed during the run')
    report = dict(limit_bytes=LIMIT, system_page_bytes=os.sysconf('SC_PAGE_SIZE'), results=results,
                  sandbox=attestation, scope=__doc__, pinned_sha256=pins, inputs_unchanged=True,
                  fixture_sha256=hashlib.sha256(FIXTURE).hexdigest(), clean_exit=client.proc.returncode == 0,
                  failure=str(failure) if failure else None)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    if failure:
        raise failure
    print(f'{len(results)} strict page backing-store gates passed')


if __name__ == '__main__':
    main()
