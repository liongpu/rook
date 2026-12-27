# Native finite AI waits: Rook 0.58

An explicit AI `wait` can use a worker-owned macOS kernel timer with reduced
coalescing. The page's monotonic timer deadlines, selectors, snapshots and
published-ref invalidation remain unchanged. The bounded Rust input channel
still owns every command/resource delivery and its FIFO/backpressure. Ordinary
receives and background timers keep the standard blocking path.

The same path covers the broker's bounded document-completion waits during a
requested navigation. It is selected by a typed WorkerCommand::Wait, including
these internal waits, and cannot be enabled by page code on its own.

```mermaid
sequenceDiagram
    participant A as AI client
    participant B as Rust broker
    participant W as Worker event loop
    participant K as Owned kernel queue
    A->>B: wait(selector, timeout <= 2s)
    B->>W: Validated Wait
    W->>W: Run due work, test selector
    W->>K: Arm one finite timer, block
    alt Broker delivers IO or command
        B->>W: Enqueue bounded input
        W->>K: Fixed user wake notification
    else Timer expires
        K-->>W: Timer event
    end
    W->>K: Cancel remaining timer
    W->>W: Recheck FIFO and monotonic deadline
    W-->>B: Result and fresh snapshot
    B-->>A: Response
```

The worker input channel creates one close-on-exec kernel queue and uses two fixed event
IDs: a coalesced user notification and one finite timer. No new thread, network,
filesystem authority, page pointer, QoS or global scheduling setting is added.
Precise waits are bounded to two seconds. Senders enqueue before checking the
receiver's activation flag; activation precedes its queue check. This covers
messages arriving before native timer registration as well as during the wait.
Closing the last sender also notifies an active receiver. Normal receives skip
the native notification syscall.

The kernel event is only a wake hint. After any event the receiver checks the
Rust queue and original monotonic deadline again, so stale/coalesced notifications
cannot become missing input or an early timeout. The timer is cancelled on return;
the next wait cannot inherit it. Update syscalls retry interruptions at most eight
times. The blocking `kevent64` call also receives a finite `timespec` computed
from the original deadline. A zero-event return or an interruption rechecks that
deadline. The syscall timeout can wake an empty queue even if the one-shot
event is not delivered. Native failure becomes sticky and the worker exits
when it observes the failure. Both wake mechanisms depend on OS scheduling.

The runtime watchdog uses a second queue when a worker creates its first
JavaScript realm. Its one-slot channel coalesces repeated notifications, and its
timer uses the operation's absolute deadline. The watchdog rechecks that deadline
and the armed target under its state lock before interrupting V8.

## Wake ordering

Activation, each queue recheck and the sender's notification decision use the
same mutex. Senders enqueue before taking it; receivers never hold it while
blocking in the kernel. This supplies a direct synchronization relation instead
of relying on observation ordering between independent atomic and queue internals.

| Interleaving | Result |
| --- | --- |
| Send/notification decision precedes activation | Unlock/lock makes the completed enqueue visible to the next queue check. |
| Activation precedes notification decision | The sender observes active and posts the fixed kernel wake. The next queue check takes the mutex after notification. |
| Receiver has already consumed input/ended the wait | A later message stays in the bounded FIFO; the next activation checks it before blocking. |

Native events can coalesce without losing data. A wake-lock poison is terminal
when observed, alongside sticky native failures. The full initial328-test/163-command
pass was retained as superseded diagnostic evidence; all functional gates are
repeated on the final mutex-based source before any qualifying measurement.

## Native and authority boundary

The original `rook-channel` crate has no external dependency. Safe Rust owns the
channel, mutex-protected activation/failure state and descriptor lifetime. One deny-by-default
macOS module scopes public `kqueue`, `fcntl(F_SETFD, FD_CLOEXEC)` and `kevent64`,
plus construction of a uniquely-owned `OwnedFd`. Its 48-byte, 8-byte-aligned
SDK-shaped event buffers contain fixed scalar IDs and zero opaque fields. No
callback or page-controlled pointer crosses this boundary. The descriptor is
not exported and drops after all native users release their shared ownership.

[The macOS kqueue interface](https://keith.github.io/xcode-man-pages/kqueue.2.html)
describes the timer and user filters. The current public SDK provides the ABI
checked by the independent C probe, including member offsets and flag constants.
The gate runs user notification, timer cancellation and expiry under the current
worker sandbox with only its executable literal substituted. Existing sandbox,
broker TLS/origin/SSRF/resource authority and parent CPU/RSS guard remain intact.
This does not establish syscall/OS-escape or release security equivalence.

Fourteen Rust gates exercise bounds, no early timeout, message/wait races,
disconnect, FIFO/backpressure, multiple senders, alternating receive paths,
sticky failure/poisoned locks, descriptor flags and cancelled-timer reuse. Actual agent/HTTP
gates exercise a page timer, stale refs, 128 timer waits without descriptor
growth, Fetch delivery without duplicate IO, timeout recovery and another
session's JS/storage. The stdlib-only `examples/precise_wait.py` exercises the
packaged pair after generated build tools are removed.

## Final frozen normal-build observations

The final737-input pair passed329 Rust tests,163 functional commands and56
post-clean smokes. Separate startup-profile Clippy/provenance gates passed; the
ordinary binaries exclude trace bytes. Final comparative raw evidence is separate
from every exploratory/superseded run below.

Two warm Obscura runs retain5440 measured workflows (Rook2720 correct,
Obscura1020 correct). Six shared profiles qualify: Rook lower p50/p95/CPU and higher
serial throughput in both runs6/6; strictly lower sampled RSS5/6. Keyboard RSS is
lower once and tied once (24.125MiB each in run2). All other capability mismatches
remain ineligible for comparative claims. See [warm results](WARM-BENCHMARKS.vi.md).
Cold remains0/15 shared tasks with lower Rook p50, despite875/875 correct outputs.
The25-task Chrome/Firefox contract retains12,750 correct workflows and150 clean
exits; this does not establish full browser/render/security parity.

Whole-version0.57 ->0.58 startup observations, same output/configuration:

| Header wait ms | p50 old/new ms | Sampled tree RSS old/new MiB |
| --- | --- | --- |
| 0 | 18.8126 / 18.4960 | 19.1719 / 19.2969 |
| 25 | 39.3194 / 39.7724 | 17.2500 / 18.5156 |
| 100 | 117.1220 / 117.8878 | 19.0469 / 18.9688 |

Both favorable and unfavorable observations remain. Header delays25/100ms have
slightly higher new p50; RSS directions differ. Warm text-replace roundtrip p50 is
0.071333 ->0.072625ms, text-append0.083250 ->0.083625ms. No isolated feature/startup/
RAM improvement or energy measurement follows from these whole-version results.

## Exploratory evidence and limits

Pre-formal source-matched native guard diagnostics found about 19 microseconds
for 27 direct guard checks, while a 25ms channel timeout woke around33ms with or
without the guard. Changing only the temporary probe thread's QoS did not resolve
the latency; no QoS change was shipped. An independent C SDK experiment under the
worker sandbox observed p50 33.333ms with the normal kernel timer and25.027ms
with reduced coalescing. These are native diagnostics, not browser speed claims.

An exploratory ordinary-build 0.57 -> 0.58 MCP A/B retained140 correct measured
workflows, four excluded warmups and four clean exits on the unchanged form and
keyboard timer fixtures. Form p50 was33.254 ->28.181ms; keyboard36.368 ->28.326ms.
Each version/profile had30 timing/CPU and5 separate memory workflows. Small
sampled RSS increases and every sample remain recorded. This binary preceded the
final bounded-interruption retry, source-format and wake-state mutex edits; it was not the frozen release
candidate. Qualifying release, Obscura and Chrome/Firefox comparisons are run
separately on the final unchanged input set; no isolated causal/energy claim is
inferred from these exploratory results.

One later functional run exposed a Chrome-oracle readiness race: the destination
URL was visible before `documentElement` existed, so the poll threw a TypeError.
The failure journal/partial report and exact helper source are retained. The poll
now requires a non-null root before checking the same ready marker and complete
state. An owned root-less Chrome document must return false without throwing;
all141 corpus expectations and request checks remain unchanged. Full functional
gates are repeated after this harness change; no qualifying measurement had begun.

An additional functional attempt failed one startup diagnostic without its
failing response being retained by the older driver. The driver now saves exact
response/stderr, task/trial/pair/source pins and completed samples on a mismatch.
Six targeted60-run invocations retained2160 correct workflows, including five
invocations alongside the owned Chrome failure-case corpus. This does not explain
the original mismatch or prove it fixed. Separately, five Chrome dump-dom cases
returned correct DOM but failed with exit2/teardown-watchdog diagnostics; they
remain failed attempts. The five-case coupled reproduction later exited cleanly.
All failures and reproductions are retained; no output/exit/count requirement or
qualifying benchmark sample was relaxed or discarded. Recurrence remains an
explicit diagnostic/release concern; production is not claimed.

Reducing timer coalescing can cost energy. The path is limited to explicit AI
waits; battery/power impact, supported release backends, sustained fuzz/sanitizers,
independent audit and full task-source/WebIDL/browser compatibility remain open.
Host starvation can still delay waking. This change does not finish hard native
or global browser quotas, V8 heap sandbox, signed updates, desktop or the full goal.
