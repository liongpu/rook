# Script IO and event loop checkpoint 0.7

The worker runs JavaScript on one execution thread. A bounded stdin reader feeds
commands/deliveries; the main loop blocks until input, the nearest timer deadline
or a bounded wait deadline. It does not send an IPC tick every 5-10 ms. A single
bounded output writer preserves event/reply order. Timer callbacks and script
completion run while the public AI client is idle, with the same V8 watchdog,
console bounds and per-document quotas as foreground execution.

Parser-blocking classic scripts pause the existing parser/isolate and use the
broker's matching resource reply. Earlier inline scripts are not replayed.
Defer scripts run after parse and before DOMContentLoaded. Async scripts use
private resource events and delay the document load event while pending, without
blocking parser continuation. Requests are emitted as soon as prepared, including
while a later inline script is executing. Delivery executes on the JS thread.
Defer preloading is still serial; full browser scheduling/conformance is pending.

Dynamic classic inline insertion executes synchronously through a native V8
binding, without an extra microtask checkpoint inside the outer JS stack.
currentScript is restored afterward. Dynamic external scripts default to async;
explicit async=false preserves insertion execution order even when replies arrive
out of order. Preparation happens once per node, including across removal and
reinsertion. Script src/type/async/integrity/crossOrigin reflection uses native
attributes. Base URLs and prepared CORS/SRI metadata belong to that document.
Four owned task outputs matched installed Chrome, not full HTML/WebIDL coverage.
The broader target is [HTML scripting](https://html.spec.whatwg.org/multipage/scripting.html).

The broker has a lazy shared pool of two async fetch threads and a queue of 64
jobs across sessions. Workers never receive socket/file/process authority.
Each request is authorized using the broker's own document URL/generation and
bounded token credit, not an origin claimed by the page/worker. Navigation
invalidates permits; queued obsolete jobs are skipped, in-flight results are
ignored, and the worker independently rejects old-generation deliveries. A
blocking fetch already in progress may finish until its deadline; cancellation
is not an instantaneous network/CPU/memory kill mechanism.

Private normal replies echo monotonic request IDs. Async deliveries have no
reply ID and cannot satisfy a pending command. Stale event credit is bounded to
the previous generation; duplicate/unknown tokens or generations, invalid/replayed
reply IDs, oversized frames and stderr overflow cause immediate kill/reap even
while the public client is idle. Trusted native probes verify these fail paths
and that invalid events do not reach the network pool. EOF/close tears down owned
workers. These are protocol checks, not an independent security audit.

URL/IP/DNS pinning, peer verification, TLS and redirect checks apply per resource.
HTTPS documents cannot load HTTP scripts. Script CORS handles Origin/credentials
and relevant redirect taint to null. No cookies/auth credentials exist yet.
No-CORS classic scripts may load cross-origin under CORP and network restrictions;
CORP same-site conservatively requires same-origin until PSL/site support exists.
Scripts retain recognized JS MIME checks. Classic scripts use BOM/header/native
fallback; modules/JSON use UTF-8 with replacement. See RESOURCE-ENCODING.md. SRI verifies decoded raw
response bytes with SHA-256/384/512 and strongest supported metadata; cross-origin
SRI requires CORS. Metadata parsing remains conservative. Full Fetch/CORS/COEP
semantics remain a target, not a claim from this subset. See
[Fetch](https://fetch.spec.whatwg.org/) and [SRI](https://www.w3.org/TR/sri/).

| Resource | Current bound |
| --- | --- |
| Document | 256 KiB encoded/decoded/normalized HTML, 4,096 DOM nodes, depth 128, 4 MiB cumulative DOM strings |
| External resources | 16 script grants/document, each representation and decoded source at most 2 MiB |
| Classic scripts | 64/document, total inline + external + dynamic source 8 MiB |
| Network | Document GET chain 10 s; each queued resource deadline 10 s; initial script settle 12 s |
| JS load work | 250 ms cumulative through load completion, excluding network/idle waits |
| Later JS operation | 250 ms watchdog; native quota faults invalidate the realm |
| IPC | 512 KiB/frame; command deadline 3 s; private wait up to 2 s |
| Native queues | Bounded existing worker/control queues; 8 leased bulk frames/session; shared async fetch queue 64 |
| Console | 64 KiB cumulative through load; then bounded undelivered output between responses |

Timers use a monotonic Rust clock, IDs/nesting and private JS callback maps.
Cancellation is shared between clearTimeout/clearInterval. queueMicrotask uses
V8's explicit queue. Ordinary page/callback exceptions become bounded warnings;
quota/termination faults remain fatal. A page cannot forge a quota fault by
throwing a similarly worded Error. Full ErrorEvent/Promise rejection reporting
is still incomplete. The target includes
[HTML timers](https://html.spec.whatwg.org/multipage/timers-and-user-prompts.html#timers).

| Timer resource | Current bound |
| --- | --- |
| Active timers | 128/document, including the exact full 128-task batch |
| Created IDs / fired tasks | 4,096 each/document |
| Ready tasks | 128/operation |
| queueMicrotask registrations | 4,096/document; Promise jobs also constrained by heap/watchdog |
| Nested delay | Minimum 4 ms after level 5 |
| CLI fixed settle / AI wait | 0..2,000 ms, executed in the worker without broker polling |

Idle console/errors are buffered for the next public response. There are no
unsolicited public API response lines. Due DOM mutations invalidate native refs;
realm_valid allows resnapshot after a target/revision rejection. Navigation
intent is retained while idle. The broker currently follows it on the next API
call, skips actions on the departing document, and reports
interrupted_by_navigation. Automatic idle navigation/history remains unfinished.

### Content Security Policy

For HTML network documents, the broker takes the SHA-256 sources from
`script-src-elem`, `script-src`, or `default-src`, in that order of precedence.
A hash must appear in every enforcing response header. The broker carries the
intersection from the final response to the worker in the private document-load
command, including chunked loads. Report-only headers leave this decision unchanged.

The worker checks the decoded, newline-normalized source by SHA-256 before compiling
a parser-inserted classic inline script. HTML meta CSP revokes subsequent grants.
Combined headers, duplicate directives, sandbox and Trusted Types directives,
and excess metadata select conservative denial. Only standard padded SHA-256
sources can grant execution in this subset. External scripts,
modules, import maps, inline handlers, dynamic script insertion, string code
generation, Wasm compilation, Fetch and image requests remain blocked under CSP.
[Stylesheets follow a separate response policy](STYLESHEETS.md#response-content-security-policy).
Trusted-client evaluation remains explicit. Native quota errors are separate from
ordinary script exceptions. Full directive enforcement remains open.

Remaining: CSS/Wasm module types/full module policies, full Fetch/streams/credentials/XHR jobs, continuous autonomous
navigation, V8 platform foreground jobs (including async Wasm tasks), dynamic
markup writes, cookies/storage, iframe/full origin/CSP/COEP/WebIDL models, WPT/
fuzz/sanitizer coverage, hard native memory/CPU controls and rendering. Lifetime
budgets are prototype policy, not final limits for long-lived general browsing.
Goal remains active.

Fetch Request/body/headers/preflight jobs share the broker pool; their separate bounds and
semantics are documented in [FETCH.md](FETCH.md). Fetch does not delay the
document load event: use AI wait on a DOM predicate or explicit CLI settle.

HTML string APIs now mark their parsed scripts inert in Rust. These scripts
never become executable resources on reinsertion. Full-parser template scripts
and separately created scripts retain their normal preparation path when moved
into the connected document. See [FRAGMENTS.md](FRAGMENTS.md).

ES modules now share the same resource pool and 16-resource/8-MiB page script budgets (2 MiB/file).
Classic defer resources start loading at discovery and hold replies for ordered
execution alongside parser module roots. Static/dynamic graph/cache/TLA behavior
and native CORS/CSP/realm isolation are documented in MODULES.md.

Import-map aliases/scopes/integrity and JSON typed modules now use the same native
broker grants. URL/type cache entries stay document-local. JSON labeled as classic
script is rejected independently; strict type-specific MIME and normal CORS/SRI
apply. Mixed dynamic classic/module async=false roots share ordered-asap execution.
See MODULES.md for bounds and declared Chrome differences.

Checkpoint0.49 uses bounded scalar-aligned text transfers inside the unchanged
512 KiB frame limit. AI evaluate remains64 KiB and CSS remains64 KiB/file,
256 KiB/document. See [SCRIPT-STREAMING.md](SCRIPT-STREAMING.md).
