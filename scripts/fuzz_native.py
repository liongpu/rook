#!/usr/bin/env python3
"""Run the ASan fuzz targets for the native Rook DOM and worker ingress."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("html_dom", "worker_ingress")
FIXTURES = (
    "inline-dom.html",
    "template-document.html",
    "fragment-document.html",
    "namespaces-document.html",
    "warm-native-form.html",
    "shadow-root-api.html",
    "generated-content.html",
    "css-mask.html",
    "complex-selectors.html",
    "relational-selectors.html",
    "form-selectors.html",
    "scoped-selectors.html",
    "positional-selectors.html",
    "escaped-selectors.html",
    "mutation-observer.html",
    "collapsed-table.html",
    "grid-percentage.html",
)
RESULT = re.compile(r"^#(\d+)\s+DONE\s+cov:\s*(\d+)\s+ft:\s*(\d+)", re.MULTILINE)
DURATION = re.compile(r"^Done \d+ runs in (\d+) second\(s\)", re.MULTILINE)
RSS_LIMIT_KIB = 2 * 1024 * 1024


def fingerprint(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def code_inputs():
    paths = [
        ROOT / "Cargo.toml",
        ROOT / "Cargo.lock",
        ROOT / "fuzz/Cargo.toml",
        ROOT / "fuzz/Cargo.lock",
        Path(__file__).resolve(),
    ]
    for directory in (
        "fuzz/fuzz_targets",
        "crates/rook-dom",
        "crates/rook-css",
        "crates/rook-protocol",
        "crates/rook-layout",
        "crates/rook-font",
        "crates/rook-image",
        "vendor/url-2.5.9",
    ):
        paths.extend(path for path in (ROOT / directory).rglob("*") if path.is_file())
    paths.extend(ROOT / "benchmarks/fixtures" / name for name in FIXTURES)
    return {str(path.relative_to(ROOT)): fingerprint(path) for path in sorted(paths)}


def wire(id_, kind, request=None):
    command = {"command": kind}
    if request is not None:
        command["request"] = request
    return (json.dumps({"id": id_, "command": command}, ensure_ascii=False) + "\n").encode()


def seed_corpora(run):
    html = run / "html_dom/corpus"
    html.mkdir(parents=True)
    for index, name in enumerate(FIXTURES):
        fixture = (ROOT / "benchmarks/fixtures" / name).read_bytes()
        (html / name).write_bytes(bytes([index]) + fixture)
    variants = (
        b"<!doctype html><div><template shadowrootmode=open><table>Text<tr><td>Cell",
        b"<!doctype html><table>note<tr><td><template><span>inside</span></template></td></tr></table>",
        b"<noscript><p>fallback</noscript><svg><foreignObject><p>HTML</p></foreignObject></svg>",
        b"<article data-selector='article:has(+ article > .ready, ~ .special)'></article>"
        b"<article><div class=ready></div></article><article class=special></article>",
        b"<form data-selector='form:has(input:indeterminate) select:enabled option:checked'>"
        b"<input type=radio name=r><select><option selected>Ready</option></select></form>",
        b"<main><article data-selector=':scope > section:has(> a)'><section><a>Target</a></section></article></main>",
        b"<ul data-selector='li:nth-last-child(-2n+3 of li.pick, :nth-child(2n))'>"
        b"<li class=pick></li><li></li><li class=pick></li><li></li></ul>",
        br"<p id='1' data-selector=':is(#\31 ,#x\,y\))'><p id='x,y)'>",
        "<select><option>α<option>β</select><p>A &amp; B &#x1f642;".encode(),
        b"<div id=same><template><i id=same></i></template><b id=same></b></div><p id=same>",
        b"<div><template shadowrootmode=open><em id=x></em></template><i id=x></i></div>",
        b"<style>#row{display:flex;width:100px}.fixed{width:65px;max-width:60px;flex:none}"
        b".scrolling{width:80px;overflow:hidden}#field::before{content:attr(title)}"
        b"#field::after{content:'!'}#field.alternate::after{color:blue}</style>"
        b"<div id=row><div id=field class=fixed title=before>UnbreakableText</div>"
        b"<div class=scrolling>UnbreakableText</div></div>",
    )
    for index, fixture in enumerate(variants):
        (html / f"context-{index}").write_bytes(bytes([index * 2 + 1]) + fixture)

    ipc = run / "worker_ingress/corpus"
    ipc.mkdir(parents=True)
    load = wire(1, "load", {"generation": 1, "request": {"html": "<p>Owned transport</p>"}})
    body = "<p>Héllo 🙂</p>"
    header = wire(3, "document_start", {
        "generation": 2,
        "bytes": len(body.encode()),
        "request": {},
        "storage": {
            "allowed": False, "writable": False, "allowance": 0,
            "local": {"entries": []}, "session": {"entries": []},
        },
    })
    chunk = wire(3, "source_chunk", {"generation": 2, "token": 0, "offset": 0, "source": body})
    end = wire(3, "source_end", {"generation": 2, "token": 0})
    inputs = {
        "load-reset": bytes([0]) + load + wire(2, "reset"),
        "received-document": bytes([4]) + header + chunk + end,
        "unfinished-frame": bytes([8]) + header + chunk + end[: len(end) // 2],
        "chunked-document": bytes([21]) + body.encode(),
        "chunked-resume": bytes([26]) + body.encode(),
        "chunked-deliver": bytes([31]) + body.encode(),
    }
    for name, data in inputs.items():
        (ipc / name).write_bytes(data)


def stop(process):
    if process.poll() is None:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    process.wait()


def resident_sizes(pids):
    command = ["/bin/ps", "-o", "pid=", "-o", "rss=", "-p", ",".join(map(str, pids))]
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode not in (0, 1) or result.stderr:
        raise RuntimeError(f"Cannot sample fuzzer RSS: {result.stderr.strip()}")
    return {int(pid): int(rss) for pid, rss in map(str.split, result.stdout.splitlines())}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binaries", type=Path, required=True, help="Directory containing ASan fuzz binaries")
    parser.add_argument("--work", type=Path, required=True, help="New scratch directory for corpus and findings")
    parser.add_argument("--reports", type=Path, required=True, help="New directory for logs and evidence")
    parser.add_argument("--seconds", type=int, default=300)
    parser.add_argument("--target", choices=TARGETS, help="Run just one target, by default run both")
    parser.add_argument("--seed", type=int, default=20261215)
    args = parser.parse_args()
    if not 1 <= args.seconds <= 86_400 or not 1 <= args.seed <= 2**31 - 2:
        parser.error("Choose 1 to 86400 seconds and a positive signed 32-bit seed below INT_MAX")
    targets = (args.target,) if args.target else TARGETS
    executable = {name: (args.binaries / name).resolve(strict=True) for name in targets}
    for path in executable.values():
        linkage = subprocess.check_output(["/usr/bin/otool", "-L", path], text=True)
        if not any(".asan." in line for line in linkage.splitlines()[1:]):
            parser.error(f"Expected an AddressSanitizer build: {path}")
    work, reports = args.work.resolve(), args.reports.resolve()
    if work == reports or work.exists() or reports.exists():
        parser.error("Choose distinct, new directories for work and reports")
    work.mkdir(parents=True)
    reports.mkdir(parents=True)
    seed_corpora(work)
    sources = code_inputs()
    binaries = {name: fingerprint(path) for name, path in executable.items()}
    seeds = {
        name: {path.name: fingerprint(path) for path in sorted((work / name / "corpus").iterdir())}
        for name in targets
    }
    env = {**os.environ, "ASAN_OPTIONS": "abort_on_error=1:detect_leaks=1"}
    active = {}
    peaks = dict.fromkeys(targets, 0)
    rss_stops = set()
    started = time.monotonic()
    try:
        for name in targets:
            offset = TARGETS.index(name)
            scratch = work / name
            findings = scratch / "findings"
            findings.mkdir()
            command = [
                str(executable[name]),
                str(scratch / "corpus"),
                f"-max_total_time={args.seconds}",
                f"-seed={args.seed + offset}",
                "-max_len=16384",
                "-timeout=8",
                "-rss_limit_mb=0",
                f"-artifact_prefix={findings}/",
            ]
            with (reports / f"{name}.log").open("wb") as stream:
                process = subprocess.Popen(
                    command, env=env, stdout=stream, stderr=stream, start_new_session=True,
                )
            active[name] = (process, command)

        # libFuzzer's detached RSS watchdog was flagged by LeakSanitizer at
        # shutdown on Apple Silicon. Sample from the runner to keep LSan on.
        deadline = started + args.seconds + 45
        while time.monotonic() < deadline:
            running = {
                process.pid: name for name, (process, _) in active.items() if process.poll() is None
            }
            if not running:
                break
            for pid, rss in resident_sizes(running).items():
                name = running[pid]
                peaks[name] = max(peaks[name], rss)
                if rss > RSS_LIMIT_KIB:
                    rss_stops.add(name)
                    stop(active[name][0])
            time.sleep(0.5)
    finally:
        for process, _ in active.values():
            stop(process)

    rows = {}
    for name, (process, command) in active.items():
        log = (reports / f"{name}.log").read_text(errors="replace")
        done = RESULT.search(log)
        duration = DURATION.search(log)
        count, edges, features = map(int, done.groups()) if done else (0, 0, 0)
        findings = sorted(path.name for path in (work / name / "findings").iterdir())
        rows[name] = {
            "command": command,
            "exit_code": process.returncode,
            "executions": count,
            "covered_edges": edges,
            "coverage_features": features,
            "findings": findings,
            "duration_seconds": int(duration.group(1)) if duration else None,
            "sampled_peak_rss_kib": peaks[name],
            "stopped_for_rss": name in rss_stops,
            "corpus_files": sum(path.is_file() for path in (work / name / "corpus").iterdir()),
            "completed": process.returncode == 0 and bool(done and duration) and not findings,
        }
        print(name, count, "executions,", features, "features, exit", process.returncode, flush=True)
    unchanged = sources == code_inputs() and binaries == {
        name: fingerprint(path) for name, path in executable.items()
    }
    report = {
        "scope": "Coverage-guided libFuzzer and AddressSanitizer runs on " + ", ".join(targets),
        "targets": list(targets),
        "time_budget_seconds_per_target": args.seconds,
        "sampled_rss_limit_kib": RSS_LIMIT_KIB,
        "asan_options": env["ASAN_OPTIONS"],
        "inputs_unchanged": unchanged,
        "seed": args.seed,
        "seed_sha256": seeds,
        "source_files_sha256": sources,
        "executables_sha256": binaries,
        "results": rows,
    }
    (reports / "fuzz.json").write_text(json.dumps(report, indent=2) + "\n")
    return 0 if unchanged and all(row["completed"] for row in rows.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
