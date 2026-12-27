# Startup phase diagnostics: Rook 0.56

Rook can build a separate `startup-profile` pair to locate cold startup cost.
The normal release compiles all trace calls out and contains no trace marker.
There is no page-controlled or runtime switch. The original pre-exec
`sandbox-exec` deny-default launcher, environment clearing, TLS and broker
permissions remain in the normal browser.

```mermaid
sequenceDiagram
    participant D as Owned diagnostic driver
    participant B as Rust broker
    participant S as Pre-exec OS sandbox
    participant W as Worker / V8
    D->>B: Open fixture
    B->>S: Spawn fixed sibling worker
    par Document fetch
        B->>B: Validate and fetch HTTP document
    and Worker preparation
        S->>W: Execute with deny-default policy
        W->>W: Initialize V8 platform / choose startup image
    end
    B->>W: Load validated document
    W->>W: Create isolate / context and execute
    W-->>B: Result
    B->>W: Kill / reap and close IPC
    B-->>D: Validate exact output
```

Build the separate diagnostic pair after the normal build:

```sh
sh scripts/build.sh
python3 -B scripts/prepare_startup_profile.py
python3 -B scripts/profile_startup.py --profile target/startup-profile/release/rook --normal target/release/rook
```

For a normal pair built with `--heap-sandbox`, use the same V8 configuration
for the diagnostic pair. Separate output paths preserve earlier evidence.

```sh
python3 -B scripts/prepare_startup_profile.py --heap-sandbox \
  --target-dir target/startup-profile-strict --output target/startup-profile-strict.json
python3 -B scripts/profile_startup.py --profile target/startup-profile-strict/release/rook \
  --normal target/release/rook --build-proof target/startup-profile-strict.json \
  --output target/startup-profile-strict-run.json
```

The builder records exact source/harness/data and diagnostic executable hashes.
The driver checks those inputs before and after its run. It uses owned static
and inline-DOM fixtures, with 0/30 ms response-header waits, 30 alternating trials
per pair/case. All 180 outputs and 180 HTTP responses must match. Each fixture
has one broker and one worker; every process is reaped. Startup-profile binaries
are temporary build outputs, removed after the checkpoint. They are never the
pair used for comparative performance claims.

On a machine that keeps one build, record the ordinary pair with
`profile_startup.py --record-normal --normal PATH --output NORMAL_JSON`. After
building the diagnostic pair in the same target directory, use
`profile_startup.py --profile PATH --normal-evidence NORMAL_JSON --build-proof BUILD_JSON`.
The evidence check covers source hashes, the ordinary executable hashes, every
fixture request, the expected trials and trace absence. The combined report
labels this ordering `ordinary-then-diagnostic`. Rebuild the ordinary pair in
the same directory after collecting the traces and check its hashes against
the recording before using earlier validation for the retained build. An
ordinary rebuild can regenerate the embedded V8 image. If the worker hash
differs, record the rebuilt pair and rerun artifact-bound checks on it.

The feature writes at most 24 fixed-label JSON records per process. Records carry
PID, sequence index, monotonic elapsed microseconds and Unix nanoseconds for
approximate cross-process alignment. Worker stderr retains the existing 8192-byte
limit. The driver verifies identity, bounds and within-process ordering. Normal
binaries must contain no marker and emit no diagnostic stderr.

Recorded phases include broker creation, spawn call, document fetch, worker V8
platform/isolate/context creation, Load IPC and session teardown. Intervals can
overlap. Cross-process wall-clock alignment is approximate; an interval between
spawn and worker `main` includes scheduling, loader and sandbox costs. It does
not measure each component independently. Tracing, output collection and other
functional checks can perturb timings. There is no CPU/RSS coverage in these
phase samples and no performance win is derived from them. Qualifying cold,
warm and browser-reference measurements use the ordinary pair separately.

## Observed phase samples

These are medians of the instrumented functional diagnostics, in milliseconds.
They can run alongside other correctness checks and cannot establish a speed win.

| Owned fixture / header wait | Spawn to worker main (approx.) | V8 platform | Isolate | Context |
| --- | --- | --- | --- | --- |
| static-extract / 0ms | 10.137 | 0.367 | 0.900 | 0.657 |
| inline-dom / 0ms | 10.468 | 0.372 | 0.919 | 0.679 |
| inline-dom / 30ms | 10.748 | 0.385 | 1.002 | 0.677 |

The spawn-to-main interval is larger than the three V8 intervals in these
samples. It still combines sandbox/loader/scheduling work; this is not an
isolated measurement of sandbox compilation. Raw marks, matching build proof,
inputs and all 180 outputs are in `reports/latest/startup-profile.json`.

## Rejected native activation experiment

An unlinked [research patch](../research/startup/native-policy-prototype.patch)
tried applying the same deny-default policy at the start of worker `main`,
before V8 or page input. Native read/write/network/other-executable denials and
invalid-policy early exits passed the exploratory gates. That does not prove
security equivalence: trusted loader/static/Rust startup would precede sandbox
activation, which changes the bootstrap boundary.

The pre-formal ordinary-build A/B retained 510 correct workflows. At zero header
wait, p50 was 19.973 -> 18.687 ms, while sampled whole-tree RSS rose from 18,137,088
to 21,168,128 bytes. At 25/100 ms header waits the new p50 was slightly higher. The
binary preceded a later private path-validator source edit and was never a frozen
source-matched release candidate. All observations/outliers remain in validation's
pre-measure startup diagnostics; no isolated speed claim is made. The cost and
boundary tradeoff did not justify using this prototype by default.

A separate no-input diagnostic used `/usr/bin/true` with the same worker rules
and replaced only the executable literal. Across 60 alternating samples per
path, the direct control took 1.91 ms p50 and 1.07 ms median CPU. The current
`sandbox-exec` path took 8.89 ms p50 and 7.42 ms CPU. An experimental thin native
launcher applied the same rules before exec and took 9.56 ms p50 and 7.88 ms
CPU. Rook retains the current launcher. The diagnostic measures startup
overhead for the no-op executable. It does not isolate the sandbox compiler
from loader costs. The command, source and samples are in
`reports/pre-exec-startup`.

Rook still needs hard native CPU/RSS limits, a release sandbox on supported
platforms, V8 heap sandbox, sustained fuzz/sanitizer coverage, independent audit,
signed packaging/updates, desktop UI and much broader web compatibility. This
checkpoint does not establish production security or a Chrome replacement.

Execution diagnostics also retain up to 48 selected phase events per worker
segment, independently of the script/control ring. Both scroll measurements,
`DOMContentLoaded`, `load`, their returns and microtask checkpoints include
monotonic time and main-thread CPU. Names are fixed host labels; no page values
are recorded. Output still shares the existing cumulative 5,400-byte trace
budget and the unchanged 8,192-byte worker stderr boundary. Missing or
unfinished phases must remain missing in analysis. Compile-time traces can
change scheduling and do not qualify as normal benchmark results. The
allocation sandbox probe requires empty stderr, so a trace-enabled run cannot
qualify that gate. Rebuild in place without the feature and rerun it.
