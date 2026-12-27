# Parent-enforced worker budgets: Rook 0.57

The broker now watches every persistent worker even while the AI client is idle.
It reads native CPU, RSS and task peak footprint, then kills a worker that exceeds
a fixed budget. The existing pre-exec deny-default sandbox remains unchanged.
This covers native Rust/C++ work and external ArrayBuffer memory that the V8 JS
heap limit alone does not bound.

Default policy per worker process:

| Resource | Budget |
| --- | --- |
| CPU, all worker threads over process lifetime | 30 seconds |
| Current sampled RSS | 256 MiB |
| Maximum observed kernel task peak footprint | 256 MiB |
| Background sampling interval | 10 ms |

CPU is not reset by Load/Reset or a new document. The broker retains observed task
peaks across exec. Both one-shot and persistent workers have one parent monitor;
parent command checks and the same30s/256MiB/10ms limits remain.

## Aggregate worker RSS per broker

Managed sessions under the same broker share a 512 MiB allowance for the sum of
their latest RSS samples. One worker can still use up to 256 MiB, subject to
its own lifetime CPU and observed peak-footprint limits. The same check runs
at bootstrap, during calls, and while the client is idle. A sample replaces the
worker's previous charge. If accepting the sample would exceed the shared
allowance, the broker kills that worker and revokes its document authority.
The worker's accepted charge is removed after retirement. Other sessions keep
their state. A reaped worker gives its charge back even when its session record
remains open.

`rook resource-check` starts three bounded native memory holders beside a
working session. The first two reach at least 190 MiB of RSS each. The next
holder crosses the shared allowance while each worker stays below 256 MiB.
The gate checks SIGKILL while idle, removal of resource/cookie/storage grants,
stable errors on Reset and Load, and a healthy session's JavaScript result.
It closes one holder and starts a replacement with the retired session still
present. The native mode is selected by the local diagnostic, outside the AI
or page API.

The aggregate uses sampled resident bytes. Shared mappings can contribute to
more than one process's RSS, and short-lived peaks can fall between samples.
The broker's own heap, independent browser invocations, and aggregate CPU remain
outside this allowance.

## Worker allocation allowance

The worker shares a 224 MiB allowance between its Rust allocator and the
backing stores tracked by its V8 allocator. Reservations count as soon as
allocation starts. A Rust reallocation holds both charges until the system
allocator returns because it may need both blocks during a copy. Failure
returns the new reservation and preserves the original block. Deallocation
returns the charge after releasing the allocation. The budget applies to the
whole worker across Load and Reset.

Fallible Rust allocation returns an error on exhaustion. An infallible Rust
allocation terminates the worker on allocation failure. The broker observes the
owned child's exit, closes the grant gate, revokes resource, cookie and storage
authority, then releases the worker's sampled RSS charge. The local resource
diagnostic checks denial, reuse after a free, and idle retirement while an
independent session continues to execute. The private worker-ready handshake
requires version 2, which rejects older workers before sending commands.

The 224 MiB sum measures requested Rust allocations through this allocator.
Allocator metadata and retained pages, stack, mappings, V8 and other native
allocations use their respective controls and the sampled process guard. The
trusted local RSS diagnostics allocate directly through the system allocator to
exercise the process guard independently. This allocator follows Rust's
[GlobalAlloc contract](https://doc.rust-lang.org/std/alloc/trait.GlobalAlloc.html).

On the strict macOS builds, 516 cold inline-DOM workflows returned the same
output across both versions and three response delays. At 0 ms added delay,
cold p50 was 21.72 ms before the allocator change and 21.60 ms after it. In the
paired warm HTTP/1.1 redirect runs at 0 ms added delay, p50 was 2.70-2.88 ms
before the change and 2.75-2.91 ms after it. These runs include the worker
handshake and exit handling changes.

On the same warm redirect task at 0 ms added delay, the current Rook build and
Obscura v0.2.9 both returned the expected final DOM and six GETs. Rook had p50
3.00-3.09 ms and sampled peak process-tree RSS 26.94-27.53 MiB. Obscura had p50
4.47-4.58 ms and sampled peak process-tree RSS 23.83-24.80 MiB. The p50 result
varied by run at 25 ms added delay. Raw evidence, CPU, p95, throughput and build
hashes are in `reports/worker-rust-heap/`.

## Managed worker diagnostic pipe

The resource monitor waits on its worker's stderr pipe until the next
accounting sample. It drains available bytes with a nonblocking read and
keeps the original sampling deadline across wakeups. The cumulative stderr
cap is 8 KiB per managed worker. The next byte triggers the same owned-child
retirement path as a resource violation. The monitor also drains available
diagnostics on shutdown.

The broker's stdout reader continues to frame JSON from the separate stdout
pipe. The native `sandbox-check` probe sends an unfinished stdout frame while
filling stderr and checks that the broker retires the worker. Pipe tests cover
the exact cap, a subsequent byte, and closing stderr with data still pending.
The `startup-profile` build retains the bounded diagnostic records for the
trace harness. [macOS poll manual](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/poll.2.html).

With four loaded MCP sessions, the broker used 13 threads versus 17 in the
previous strict build. Six rounds per build checked all session outputs and
worker cleanup. The two version A/B runs also observed four broker threads
instead of five for a single session. Cold latency changes varied by task.

## Private startup barrier

Checkpoint0.61 adds a mandatory bounded private two-way native startup barrier for
managed workers. The child emits a fixed ready frame at main entry and blocks for
the exact acknowledgement before V8 initialization, page/probe work or request
parsing. The parent permanently seals startup accounting before acknowledging;
resource grants are forbidden before sealing. Missing/invalid bootstrap frames
or acknowledgements reject; parent wait remains bounded by3 seconds and owned
Child cleanup. No public session/page API can reopen this phase.

On macOS the launching thread polls the stdout pipe and reads only the fixed
ready frame. Partial reads share the same monotonic deadline. It restores the
pipe flags, seals accounting and writes the acknowledgement before handing
stdout to the response reader. A failed handshake retires the owned child.

The first0.61 functional run captured a stable-birth CPU counter decrease from
9,272,791ns to9,032,875ns with a resetting task footprint. An independent60-run
native exec probe reproduced26 raw decreases, including same-binary self-exec
and the current worker SBPL. Source/ABI/raw samples are retained in discovery
validation. Published [XNU exec resource copying](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_exec.c)
and [thread resource copying](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/thread.c)
provide explanatory context; they are not proof of the exact running27.2.0 kernel.

Only during the trusted, pre-input phase, a raw CPU decrease adds the entire
previous raw CPU value to a permanent conservative credit. It can overcharge;
it never refunds an observed value. The credit and observed memory peak survive
the seal and Load/Reset. After sealing, any raw CPU decrease rejects exactly as
before. Birth identity changes and accounting/ownership failures always fail
closed. This is neither an ignored error/retry nor a new page-level allowance.
The broker starts authorized document Fetch after creating the owned child and
installing its guard, overlapping the private bootstrap wait. The launch is
joined before passing a document or grant to the worker. A failed launch before
that signal starts no Fetch; a failed Fetch still joins and closes the worker.
This restores the prior overlap without opening the pre-input barrier. Normal
build A/B and diagnostics remain separate; no isolated gain is inferred.

```mermaid
sequenceDiagram
    participant A as AI client
    participant B as Broker / resource guard
    participant W as Sandboxed worker
    participant K as OS process counters
    A->>B: Navigate to document
    B->>W: Spawn deny-default worker; install guard
    par Trusted worker bootstrap
        W-->>B: Native ready frame
        B->>K: Observe and seal startup accounting
        B->>W: Exact acknowledgement
    and Broker document Fetch
        B->>B: Bounded HTTP/TLS/redirect/origin checks
    end
    B->>W: Validated document / grants
    W-->>B: Page result
    B-->>A: Result and refs
    loop While client is idle
        W->>W: Timers / native allocations
        B->>K: Sample owned worker
        K-->>B: CPU / RSS / task peak
    end
    B->>W: SIGKILL on budget violation
    B->>B: Revoke storage / cookies / resource permits
    A->>B: Action / Reset / Load with old session
    B-->>A: Resource error; recreate session
```

Grant creation and the transition to a tripped guard share a lock. A Load either
finishes creating grants before retirement revokes them, or is rejected. Errors
during command preparation use the same terminal cleanup. The guard does not
insert unsolicited protocol messages. The next requested action receives a stable
resource error; previously published refs cannot execute. A separate worker's
DOM/JS/cookies/storage remain independent. Closing a retired session and creating
a new one is an explicit trusted-client action.

The original `rook-process` crate contains only a read-only native reader. One
macOS module scopes two unsafe calls: public SDK `proc_pid_rusage` flavor 4 into a
zero-initialized 296-byte buffer, and `mach_timebase_info` into 8 bytes. Sizes,
member offsets and source bytes are pinned; an independent compiled C SDK probe
checks the layout. CPU ticks are converted with checked wide arithmetic. Normal
browser/DOM/broker logic retains its unsafe prohibition, alongside the existing
three runtime V8 callback scopes.

The C gate also exercises direct native fork under the current worker policy,
with only its own executable literal substituted. A bounded unprotected control
must succeed; the protected fork must fail with EPERM. This checks the assumption
behind per-worker accounting. It is not a complete syscall/sandbox escape audit.

## Worker descriptor isolation

A capture of the stale session-close request showed that the target worker had
already exited. A live sibling still held both ends of the target's output
pipe, including the write end that kept the broker's reader waiting for EOF.
The broker and sibling showed the same pipe endpoints in their native
descriptor tables.

The broker's macOS launcher now uses `posix_spawn` with
`POSIX_SPAWN_CLOEXEC_DEFAULT` and three explicit descriptor actions for
worker stdin, stdout and stderr. The kernel excludes other broker descriptors
at launch, including descriptors a concurrent thread has just created. The
launcher starts `/usr/bin/sandbox-exec` with the deny-default worker profile,
a fixed environment and the root working directory. The existing native
bootstrap seals ownership and CPU accounting before any page input.
[macOS posix_spawn](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/posix_spawn.2.html)

A regression test passes a synthetic pipe into the broker and checks whether
any worker inherits it. It then runs repeated sibling navigations and closes
each iframe independently, checking the surviving sibling's DOM and the
process tree on every close. The previous build inherited the synthetic pipe
in the root and both child workers. The sealed launcher excluded it from
all three workers and completed 150 navigation and close cycles. The cold
CLI control completed all 516 workflows across both builds and three
response-header delays. At 0 ms added delay the p50 was 22.14 ms on the
previous build and 22.15 ms after descriptor sealing.

```sh
target/benchmark-env/bin/python scripts/check_worker_close.py target/release/rook --output reports/latest/worker-close.json
```

## V8 backing-store allowance

Each managed runtime isolate has a 64 MiB allowance for live, fixed-length V8
backing stores. Fixed ArrayBuffers, fixed SharedArrayBuffers, and off-heap typed
array allocations share it. Multiple views of one buffer use one backing store.
The native allocator must reserve bytes from both the isolate allowance and the
worker allowance before allocating. It returns both charges on allocation
failure or when V8 frees the store. V8 reports `RangeError` if either allowance
is exhausted. Both macOS arm64 build modes delegate allocation to V8's own
allocator. The strict build keeps the backing stores inside its V8 sandbox.

The strict macOS arm64 build extends this same allowance to the accessible
pages of resizable ArrayBuffers, growable SharedArrayBuffers and WebAssembly
linear memories. It charges whole pages before initial access or growth.
Shrinking a resizable buffer returns the charge for pages made inaccessible.
Dropping the last backing-store reference releases its charge even if the
store outlives the isolate. Aliases share one backing-store charge. A Wasm move
can temporarily charge both stores while they coexist. A denied buffer operation
reports `RangeError`. A denied Wasm `memory.grow` instruction returns `-1`.

The published-archive build uses the fixed-store allowance and per-object
limits on resizable and growable ArrayBuffers. Its page-backed memory remains
subject to the sampled worker guard. The per-isolate allowance and the 32 MiB
JavaScript heap limit apply separately. The shared worker allowance omits the
JavaScript heap, allocator overhead, inaccessible reservations, engine code and
any resident pages retained after access is revoked.

The bridge builds against the exact `v8` crate headers used by Rook. Builds with
a custom Cargo registry or vendored sources can point `ROOK_V8_INCLUDE` at the
pinned crate's `v8/include` directory. The strict archive ships its patched
allocator header alongside its Rust bindings. The bridge links a symbol in the
archive to check the extended allocator ABI.

## Verification and costs

`scripts/check_resource_budgets.py` checks the actual default policy. Native CPU
continues through Reset/Load and exceeds the budget with no AI request pending;
native memory is allocated outside V8 in persistent and one-shot workers. The
parent must SIGKILL/reap, revoke grants, reject resurrection, and preserve another
worker. An independent wait4 process-tree CPU charge checks the Mach conversion.
A real HTTP page fills its fixed-store allowance with three allocation types
and receives a synchronous `RangeError` while the worker and data stay valid.
A separate session and a fresh document each allocate independently. A second
case on the published-archive build allocates resizable buffers from idle
interval callbacks to exercise the sampled RSS guard. Its published ref fails
after retirement, another page keeps state, a retired navigation performs no
HTTP request, and a fresh session starts clean. `scripts/check_runtime.py` also
checks that transferring a fixed buffer to length zero releases its charge for
reuse inside the same isolate.

Pass `--heap-sandbox` to `scripts/check_resource_budgets.py` for a strict pair.
This requires runtime attestation and keeps the native retirement cases. On the
HTTP page the ninth 8 MiB resizable buffer must throw a synchronous `RangeError`
before the RSS guard retires a worker. The check reads back bytes in the first
and eighth buffers, checks both worker identities and verifies the other
session's state. Run the default mode separately on the published V8 archive
to exercise the page-driven RSS retirement path.

The worker readiness diagnostic also holds a 192 MiB Rust reservation. A
40 MiB fixed V8 allocation is refused until that reservation is freed. The
strict diagnostic does the same for growth of a resizable buffer. Both requests
must succeed again after release, while staying below the 64 MiB isolate
allowance.

`scripts/check_page_backing_store_budget.py` exercises the strict binary over
HTTP and MCP. It mixes all four backing-store types in one isolate, verifies
initial and growth denial, checks shrink and release, tests both JavaScript and
Wasm instruction growth, and verifies session isolation and idle page recovery.

Rust gates cover conversion overflow, actual process reads, CPU/memory boundaries,
observed peak retention across exec, failed-accounting kill, reaped-child safety,
and grant creation racing retirement. These are integration/policy checks, not
sustained fuzz, sanitizer coverage or independent audit. Retained correctness and
performance reports must use the same frozen normal pair. Guard queries/locks,
one thread per persistent worker and libproc linkage add CPU/RSS cost; no isolated
speed or RAM improvement is inferred from this feature.

In the 0.57 frozen functional run, the native CPU worker was killed at an observed
30.014718083 CPU seconds (15.171 seconds idle wall time with two busy threads).
Independent wait4 charged30.142146 seconds to the CLI and waited descendants.
The idle native memory worker was detected at268,763,136 RSS bytes against the
268,435,456-byte policy. These are observed trips, including overshoot, rather
than guarantees that allocations never pass the threshold.

## Recorded normal-build version A/B

Same frozen fixtures and exact outputs, 0.56.0 -> 0.57.0.
Host is not isolated. These are whole-version observations, not an isolated
guard cost or a faster/lighter-browser claim.

| Zero-header-delay cold fixture | Old | New |
| --- | --- | --- |
| p50 ms | 14.6230 | 14.6622 |
| p95 ms | 16.0019 | 15.6745 |
| Waited tree CPU ms | 12.7430 | 12.8720 |
| Sampled tree RSS MiB | 17.2031 | 17.9844 |

| Warm AI roundtrip | p50 old/new ms | p95 old/new ms |
| --- | --- | --- |
| text-replace | 0.06738 / 0.07146 | 0.08038 / 0.08518 |
| text-append | 0.07546 / 0.08104 | 0.08909 / 0.09425 |

All samples, outliers and body/CPU/RSS coverage metadata remain in
`reuse-ab.json` and `startup-benchmark.json`. Subsequent cold/warm Obscura and
two Chrome/Firefox runs are separate comparisons under their pinned contracts.

## Remaining resource and release gates

This is sampled enforcement, **not an atomic kernel hard RSS cap**. Rapid
allocation, host scheduling/starvation, and peaks hidden between samples/execs can
overshoot the budget. The stored footprint is the maximum *observed* kernel task
peak, not proof of every transient allocation. Killing occurs after detection.
The trusted broker and independent processes are outside the worker budgets.
Global browser CPU and native-memory isolation remain open. Direct library
or worker execution does not establish the broker/sandbox/guard boundaries; use
`rook` with its packaged sibling worker.

An owned macOS 27.2.1 probe showed RLIMIT_CPU(1,1) can be passed when SIGXCPU is
ignored. Native fatal CPU-monitor setup on an owned child returned EPERM. Low
DATA/AS limits were rejected for the existing large virtual address map; those
are not a valid 256 MiB physical-memory policy for this experiment. No host settings,
permissions or other processes' limits were changed. These observations reject a
specific proposed backend; they do not prove all kernel resource mechanisms are
unavailable. The [Apple resource-limit interface](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/setrlimit.2.html)
and current SDK are interface references; actual host probes decide claims here.

The current worker installs an `RLIMIT_CPU` ceiling of 31 CPU seconds before
readiness and preserves any lower inherited limit. With two busy native threads
and the broker monitor absent, the retained strict worker received `SIGXCPU`
after 31.022 combined CPU seconds. With an inherited limit of one CPU second,
it received the same signal after 1.021 seconds. The broker still samples
against the 30 CPU-second budget. The per-execution JavaScript deadline is
250 ms.

A separate control ran the usual broker resource check. In two further runs,
an independent observer suspended only the diagnostic broker while the managed
native memory probe was nearing 256 MiB RSS. The worker reached 259.50 and
259.52 MiB RSS while the broker was stopped. On resumption the broker killed
and reaped the worker, revoked its document authority and verified another
session still ran. The macOS SDK aliases `RLIMIT_RSS` to `RLIMIT_AS`, which
constrains virtual address space. The retained worker had 1.86 TiB of virtual
address space and 50.2 MiB of RSS after its live Python pathlib check.
[XNU resource constants](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/resource.h#L478-L490)
and [virtual address-space enforcement](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c#L1560-L1567).

Kernel-enforced physical memory quotas, broker heap and global CPU quotas,
release backends, sustained fuzz and audit, signing, updates, desktop and broad
web compatibility remain open. The full goal remains active.
