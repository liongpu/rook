#!/usr/bin/env python3
"""Deterministic differential smoke checks, not ECMAScript conformance.

Node is a reference only; Rook embeds V8 in its own sandboxed worker, not Node.
"""
import json
from pathlib import Path
import random
import subprocess
import sys


def main():
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/rook").resolve()
    rng = random.Random(20261214)
    scripts = [
        "let x = 0; let sum = 0; while (x < 10) { sum = sum + x; x = x + 1; } console.log(sum);",
        "let x = 1; { let x = 2; console.log(x); } console.log(x);",
        "console.log('Xin chào 🌊', true, null, undefined);",
        "console.log(NaN === NaN, 0 === -0, 1 === '1');",
        "let x = 0; false && (x = 1); true || (x = 2); console.log(x);",
        "console.log('a', console.log('b'));",
        "let x = 0; let y = 0; x = y = 3; console.log(x, y);",
        "console.log('😀' < '\ue000');",
        "const twice = x => x * 2; console.log([1, 2, 3].map(twice).join(','));",
        "function make(x) { return y => x + y; } console.log(make(3)(4));",
        "const obj = {a: 1, b: 2}; const {a, b} = obj; console.log(JSON.stringify([a, b]));",
        "class Counter { constructor() { this.n = 0; } next() { return ++this.n; } } console.log(new Counter().next());",
        "console.log((1234567890123456789n + 1n).toString());",
        "console.log(/a+/u.test('caaa'), '\\u0041', '🌊'.length);",
        "Promise.resolve(4).then(x => console.log(x * 2));",
        "async function answer() { return 42; } answer().then(x => console.log(x));",
    ]
    for _ in range(72):
        a, b, c = [rng.randrange(-100, 100) for _ in range(3)]
        scripts.append(f"console.log(({a} + {b}) * {c}, {a} < {b}, {a} === {b}, ({a} % 7));")
    for script in scripts:
        actual = subprocess.run([str(binary), "js", "--eval", script], capture_output=True, text=True, timeout=3)
        expected = subprocess.run(["node", "--eval", script], capture_output=True, text=True, timeout=3)
        if actual.returncode or expected.returncode or actual.stdout != expected.stdout:
            print(json.dumps({"script": script, "rook": actual.stdout, "node": expected.stdout,
                              "rook_error": actual.stderr, "node_error": expected.stderr}, ensure_ascii=False), file=sys.stderr)
            return 1
    print(f"{len(scripts)} differential smoke cases matched Node.js stdout; not Test262 coverage.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
