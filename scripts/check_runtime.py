#!/usr/bin/env python3
"""Exercise the packaged broker/OS sandbox/V8 worker path, not a mock."""
import argparse
import json
from pathlib import Path
import subprocess
import shutil
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', nargs='?', type=Path, default=Path('target/release/rook'))
    parser.add_argument('--require-heap-sandbox', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    count = 0

    def run(source, success=True, output=None, error=None):
        nonlocal count
        started = time.monotonic()
        process = subprocess.run([str(binary), "js", "--eval", source, "--json"], capture_output=True, text=True, timeout=5)
        elapsed = time.monotonic() - started
        response = json.loads(process.stdout)
        assert response["ok"] is success, (source, response, process.stderr)
        assert (process.returncode == 0) is success, (response, process.stderr)
        assert response["v8_version"], response
        if output is not None:
            assert response["console"] == output, response
        if error:
            assert error in response["error"], response
        assert elapsed < 4, elapsed
        count += 1
        return response

    run("console.log('Rook', [1,2,3].reduce((a,b) => a+b, 0));", output=["Rook 6"])
    run("console.log(typeof process, typeof require, typeof Deno, typeof fetch, typeof document);", output=["undefined undefined undefined undefined undefined"])
    run("console.log('a', console.log('b'));", output=["b", "a undefined"])
    run("console.log({toString() { console.log('inner'); return 'outer'; }});", output=["inner", "outer"])
    run("Promise.resolve().then(() => console.log('job'));", output=["job"])
    run("function f(){return 42;} console.log(f());", output=["42"])
    run("const bytes = new Uint8Array([0,97,115,109,1,0,0,0,1,7,1,96,2,127,127,1,127,3,2,1,0,7,7,1,3,97,100,100,0,0,10,9,1,7,0,32,0,32,1,106,11]); const wasm = new WebAssembly.Instance(new WebAssembly.Module(bytes)); console.log(wasm.exports.add(3,4));", output=["7"])
    run("""
        const limit = 64 * 1024 * 1024;
        const original = new ArrayBuffer(limit);
        try { new ArrayBuffer(1); } catch (error) { console.log(error.name); }
        original.transfer(0);
        console.log(original.detached, new ArrayBuffer(limit).byteLength);
    """, output=["RangeError", "true 67108864"])
    run("let secret = 'private';")
    run("console.log(typeof secret);", output=["undefined"])
    run("let x = ;", success=False, error="SyntaxError")
    run("throw new Error('expected');", success=False, error="expected")
    run("fetch('https://example.com');", success=False, error="ReferenceError")
    run("while (true) {}", success=False, error="deadline")
    run("Promise.resolve().then(function again() { Promise.resolve().then(again); });", success=False, error="deadline")
    run("console.log({toString() { while(true) {} }});", success=False, error="deadline")
    run("throw {toString() { while(true) {} }};", success=False)
    run("while (true) console.log('x');", success=False, error="output limit")
    run("console.log('x'.repeat(65537));", success=False, error="output limit")
    run("'x'.repeat(65537);", success=False, error="result limit")
    run("console.log('worker recovered');", output=["worker recovered"])

    probe = subprocess.run([str(binary), "sandbox-check"], capture_output=True, text=True, timeout=10, check=True)
    sandbox = json.loads(probe.stdout)
    assert all(sandbox.values()), probe.stdout
    if args.require_heap_sandbox:
        assert sandbox.get('v8_heap_sandbox_enforced') is True, probe.stdout
    count += 1
    with tempfile.TemporaryDirectory(prefix="rook-validation-") as temporary:
        directory = Path(temporary)
        copy = directory / "rook"
        shutil.copy2(binary, copy)
        missing = subprocess.run([str(copy), "js", "--eval", "1+1", "--json"], capture_output=True, text=True, timeout=5)
        assert missing.returncode != 0
        failure = json.loads(missing.stdout)
        assert failure["ok"] is False and "missing rook-worker" in failure["error"], failure
        count += 1
        oversized = directory / "oversized.js"
        oversized.write_text(" " * (64 * 1024 + 1))
        rejected = subprocess.run([str(binary), "js", str(oversized)], capture_output=True, text=True, timeout=5)
        assert rejected.returncode != 0 and "source byte limit" in rejected.stderr, rejected.stderr
        count += 1
    print(f"{count} runtime/sandbox checks passed; not a security audit or full browser conformance.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
