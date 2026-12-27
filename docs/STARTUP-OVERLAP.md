# Document IO and worker startup

Rook 0.52 starts the existing OS-sandboxed worker before a CLI `open` downloads
the document. The broker still validates and fetches every document/redirect
through its existing network policy. The worker prepares only process-wide V8
support and the compatible build-only startup image while that IO is pending.

```mermaid
sequenceDiagram
    participant Broker as Rust broker
    participant Worker as OS-sandboxed worker
    participant Web as HTTP/HTTPS endpoint
    Broker->>Worker: Spawn through unchanged deny-default sandbox-exec
    par Checked document IO
        Broker->>Web: Validate URL/DNS/peer, fetch and check redirects/TLS/body
        Web-->>Broker: Validated document and current metadata
    and Process preparation
        Worker->>Worker: Initialize V8 platform and select compatible image
        Note over Worker: No isolate, context, DOM, URL, host, jobs or grant
    end
    Broker->>Worker: Load validated document
    Worker->>Worker: Fresh isolate, context, Rust host and document grants
    Worker-->>Broker: Bounded result and resource requests
```

The broker may queue Load while preparation is finishing. The worker starts
reading commands after preparation; its existing bounded channels and deadlines
still apply. There is no persistent process pool, shared page context, skipped
document script or faster unsandboxed path.

`Session::start_page` retains the broker's cookie store before document IO, so
Set-Cookie from the document and each redirect reaches the same store used by
subsequent scripts and cookie RPC. RAII kills and reaps this worker when fetching
or validating the request fails. Source-size errors, unsupported document MIME
and normal completion all retain bounded shutdown.

## Empty AI sessions stay lazy

`session.create` without a URL reserves a broker-side session slot and returns
the session handle. A valid `load` or the first `navigate` creates its own
sandboxed worker. Reading empty history, rejecting page actions before Load and
closing an empty session stay in the broker. A session with a URL opens its
worker as part of the guarded first-page fetch. Each loaded session owns its
worker and gains document authority through the existing Load path.

`scripts/benchmark_idle_sessions.py` measures four empty sessions and four
sessions with one identical page loaded. It samples the broker and every worker
while the sessions are open, and measures lifecycle CPU and throughput through
session close. `scripts/benchmark_session_open.py` separately measures the
time to the first page for equivalent separate and combined MCP operations.

Two paired macOS runs with four empty sessions observed zero workers and a
median settled tree RSS of 3.78-3.80 MiB. The previous build started four
workers and used 30.50-30.52 MiB. With one identical page loaded and three
empty sessions, the median settled tree RSS moved from 44.77-44.84 MiB to
25.17-25.19 MiB. The p50 for creating the four sessions and loading that page
moved from 47.38-50.48 ms to 15.99-16.62 ms. Exact output, process counts,
CPU and throughput are recorded in `reports/deferred-worker/`.

On the separate first-page benchmark with no added header delay, the p50 for
`session.create` followed by `navigate` was 17.11 ms before the change and
16.90 ms after it. The combined `session.create(url)` call was 16.38 ms.
In the two warm redirect comparisons with Obscura v0.2.9, Rook's p50 was
2.95-3.02 ms at zero added delay and Obscura's was 4.41-4.56 ms. Sampled peak
tree RSS for that active-page task was 27.50-27.55 MiB for Rook and
24.81-24.84 MiB for Obscura.

An initial prototype prepared every server. Three diagnostic samples per version
showed about 2 MiB higher summed RSS before any document was loaded. That prototype
was corrected before formal measurement. The repeated diagnostic had the same
unloaded median 6963200 bytes for both versions; loaded medians differed by 49152
bytes. These are settled diagnostics, not formal peaks, hard limits or an overall
memory result. Every diagnostic sample and the interrupted first functional pass
are retained in validation metadata; the final functional pass starts afresh.

## Evidence and measurement

`scripts/check_startup_overlap.py` holds owned HTTP responses until exactly one
actual worker executable exists. The cases check cookies with an evaluation
source at the exact size limit, default snapshots, redirect cookies with the
same worker, and worker cleanup after a MIME rejection. An oversized evaluation
source is rejected before opening a worker or requesting the URL. Process
existence establishes the order of worker startup and header delivery. Separate
probes verify OS restrictions on filesystem, network, process, IPC and deadlines.
V8 readiness at header delivery and production isolation require separate evidence.

## Initial AI navigation

Pass `url` to MCP `rook_session_create` or NDJSON `session.create` to get a
fresh session and its first page in one reply. The broker overlaps fetch with
the guarded child startup using a new cookie jar and the shared worker memory
budget. The worker owns its first document only after the bootstrap handshake.
This first navigation has no previous document grants to reset. Failed initial
fetches or page navigations drop the unregistered session and reap its worker.
Caller-supplied URLs take the ordinary HTTP/HTTPS and redirect policy path.

The native fixture checks cookies, the scripting flag, scope of refs, total live
session count, and failure cleanup. The paired benchmark uses already initialized
MCP brokers, fresh workers, and equivalent first-page payloads. It compares the
baseline and current two-call sequences with the current single-call sequence.
The three server profiles use 0, 25 and 100 ms response-header delays.

```sh
python3 -B scripts/check_session_open.py target/release/rook --live --output reports/session-open/functional.json
python3 -B scripts/benchmark_session_open.py --baseline target/cold-launch-ipc/release/rook \
  --rook target/release/rook --output reports/session-open/benchmark.json
```

`scripts/benchmark_startup_overlap.py` compares retained 0.51 and current pairs on
the same complete inline-DOM document, output and flags, with 0/25/100 ms controlled
header delays. Each version/delay has 30 timing trials, 5 separate whole-tree RSS
trials and 5 serial batches of 10 cold workflows, plus one recorded untimed warmup.
All 510 measured outputs and 516 actual HTTP requests are required. CPU uses waited
descendants; RSS is sampled summed process-tree RSS. Input and executable hashes
must remain fixed. Outliers and both versions are retained.

This controlled version A/B supplements the unchanged Obscura 0.2.9 cold corpus
and two independent warm comparisons; it does not replace them or establish
internet latency, a browser-wide win, statistical significance or isolated
causality. See [validation](VALIDATION.md), [raw startup A/B](../reports/latest/startup-benchmark.json)
and [ordering/cleanup gates](../reports/latest/startup-overlap.json).

## Remaining platform work

The existing macOS launcher and policy are unchanged. A standalone diagnostic
that called Seatbelt directly did not demonstrate a latency improvement; it
remains diagnostic source/data, with no new application unsafe bridge, native
dependency or direct worker launch. Seatbelt policy compilation accounts for
most observed launcher overhead. The SDK and local manual describe the legacy
API as deprecated; Apple's supported app packaging path is
[App Sandbox](https://developer.apple.com/documentation/security/app-sandbox),
including its [embedded helper rules](https://developer.apple.com/documentation/xcode/embedding-a-helper-tool-in-a-sandboxed-app).
Cross-platform production confinement, hard native CPU/RSS, sustained fuzz and
independent security review, signed packaging and update verification remain
requirements of the active full goal.
