# Finite waits while a document is still loading

Checkpoint0.59 fixes a document-status error discovered by navigating actual Rust
and Python documentation with the packaged0.58 browser. Both servers returned200,
but a finite internal wait reported `document is awaiting a resource reply` and
`realm_valid:false` while the parser was legitimately waiting for external CSS.
An owned server with a2.4-second CSS delay reproduced the failure at2.054 seconds.
The original response and public-site outcomes are retained in validation diagnostics.

`Engine::report` may now report unfinished loading state. It returns the existing
`document_complete:false` state without executing page commands or consuming the
parser. Ordinary Execute remains rejected during loading. The typed resource reply
still resumes the same parser and deferred actions; nothing reparses or replays the
preceding scripts. Existing snapshot capture still requires loading to have finished.
No new IO authority, timer mechanism, thread, queue, quota or registry dependency.

The broker keeps its cumulative12-second script-loading budget, checked between
worker replies; individual waits stay at most2 seconds. This is an application
boundary check, not an atomic wall-clock or kernel quota. An outstanding finite
wait/transport scheduling can delay observation. The owned sequential slow-script
case must reject within15 seconds and then recover on a fresh navigation. Worker
CPU/RSS guards, resource deadlines, native sandbox and source/result limits remain.

## Actual owned cases

`scripts/check_loading_wait.py` exercises head CSS, body CSS and404 CSS delayed
2.3 seconds, followed by a classic script. Each result must match actual Chrome:
script execution once, DOMContentLoaded once, load once, complete state, expected
computed color and paragraph text. The first two use successful CSS and the third
must preserve a healthy page after the resource error. HTTP receipts require one
request per sheet/engine, with no replay.

A fourth case checks a2.3-second module top-level await. TLA correctly does not
hold document load; a separate module output marker is awaited through consecutive
bounded selector waits. This behavior already exists in the pinned modules corpus
and is unchanged. Three exploratory versions of the new helper mistakenly assumed
TLA held load; their failures are retained and explicitly identified as helper
errors. They are not counted as passing runs or fixes to the module implementation.

Six native authority checks cover sheet receipt counts, expiration of a reference
from the prior document after delayed navigation, the other session's JS/storage,
the cumulative slow-script deadline, fresh-document recovery after that error,
and a document that remains readable after multiple stylesheet deadlines.
Both owned browser clients must exit cleanly. `examples/loading_wait.py` uses only
stdlib and the packaged pair to read `Hello Rook` after a2.15-second stylesheet.
It also runs after generated build outputs are removed.

The resource deadline bounds the body transfer. A compact error finishes the
outstanding resource request through the bounded control queue after that
deadline. If expiry prevents the first frame of a successful reply from
entering the queue, the broker sends a resource error instead. An incomplete
transfer that already sent a frame still invalidates the session. The
loopback fixture delays five stylesheet replies to exercise expiry in the
shared resource pool. After the failures, it checks the completed document
with a separate evaluate call.

## Public document corpus

`scripts/check_live_docs.py` adds GET-only Rust Learn, Python Tutorial, native
snapshot-reference click to Python Introduction, and GNU GPLv3 reading. It records
status, completed/valid realm, actual URL/title, link count, text length, a SHA256
of at most16000 UTF16 units of decoded text, and every warning. Remote bytes are
mutable, not pinned; the digest is observed output, not an HTTP body hash. No
relative timing, paint or full-site compatibility claim is made from these reads.
The harness gives navigation replies up to 30 seconds to cover both the
document request and the loading phase. Browser-side deadlines are unchanged.

The first discovery helper requested full serialized DOM plus text and exceeded
the existing result limit on Python Introduction. The helper now extracts a
bounded text prefix. That failure is retained; result quotas were not increased.
Public GET retries, if needed by the formal runner, remain recorded failures.

Actual exploratory Rust/Python pages still report unsupported stylesheet/image,
script or layout features. MDN exceeds the512-element snapshot limit, Wikipedia
exceeds the document body limit, and CERN HTTPS fails transport on this host.
These failures are retained, not called supported or bypassed by relaxing policy.
The next work includes scoped/paginated snapshot access, script/DOM gaps and site
coverage, alongside the unresolved production security and desktop/release gates.

## Evidence and limits

Formal commands and report names are tracked in
`benchmarks/validation-commands.json`. `reports/latest/loading-wait.json` and
`live-docs.json` identify the exact source and executable pair. Validation retains
pre-freeze discovery failures and the previous checkpoint's unexplained startup
mismatch and Chrome fragment teardown watchdog exit2. Later passing samples do
not establish their root causes or demonstrate a fix.

This checkpoint changes compatibility at a loading boundary. Existing benchmark
contracts remain unchanged; any timing differences are measured again against
Obscura0.2.9 and Chrome/Firefox without attributing unrelated changes to this fix.
The full browser goal remains active. No general browser win, hardened native
isolation, OS desktop, signing/update or production claim follows from these gates.

## Reference helper readiness and cleanup

The first full0.59 functional attempt stopped at History: Rook50/50 and Firefox
50/50, Chrome49/50. Chrome's reentrant-getter case never reached page execution:
the creation helper immediately observed false from `document.hasFocus()` after
activating the target. All150 browser/profile cleanups passed in that attempt.
The failure report, original frozen input set and journal are retained.

The helper now waits at most1 second for actual focus, forwarding the remaining
budget to CDP. It never emulates focus, retries a page action or skips a never-ready
state. Controlled delayed/never-ready/transport-timeout cases and16 actual fresh
contexts verify the gate. Output contracts and browser flags remain unchanged.

Discovery also found nonclean Chrome teardown in a16-context stress run. One
initial helper omitted details; a later run recorded-9 with profile removal.
The old helper's5-second natural-exit grace may have forced its group fallback,
but pre-cleanup exit/timing were not captured, so that cause is unproven. The
helper now records the pre-group exit, timeout, final code and elapsed close time,
and allows15 seconds for natural teardown before the owned-group fallback.
Nonzero exits and deadline kills still fail. A later discovery closed naturally
with0 in2.677 seconds, below the old grace; it does not prove why earlier runs
failed. These failures remain diagnostic concerns, not converted to passing data.

Controlled slow-natural and hung cleanup probes verify the longer bounded grace
and that a hung process is still killed and reports a nonzero result. Full source
freeze and all functional/benchmark phases are repeated after the helper change.
Cleanup is outside the retained navigation/evaluate timing contract; no faster
teardown or Chrome engine fix is claimed.

## Sealed0.59 evidence

Final qualifying source freeze:741 inputs,329 Rust tests,167 functional commands
and Clippy in both configurations. All final commands and11 measurement stages
passed once; the superseded functional failure and discovery attempts remain in
validation. Two reference runs:12750/12750 outputs correct,150 clean profiles.
Warm shared profiles: lower p50/p95/CPU/RSS6/6 both runs; throughput5/6, with
fetch-fragment mixed between runs. Cold lower p50 on1/15 shared tasks in one run.
These are scoped observations, not an isolated speedup attributed to this fix.

Post-clean proof:57 smokes,179 Python AST sources,122 report hashes,9 visual
hashes, two executable hashes and four unique embedded worker slices totaling
1163128 bytes. Generated cleanup removed3495222561 logical bytes/9156 files,
unknown paths0, target absent, owned runtimes0. The verified previous pair guard
was removed separately after these checks. Source/research interpreter preserved.
