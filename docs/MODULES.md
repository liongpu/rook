# JavaScript modules: checkpoint 0.18

Rust owns the per-realm module map, graph scheduling and resource accounting.
V8 compiles/links/evaluates ECMAScript modules, live bindings, namespaces, cycles
and top-level await. All IO goes through the existing Rust network broker and
bounded two-thread pool; the sandboxed worker gets no new OS/network authority.
This is a bounded HTTP(S) module implementation, not full HTML/WebIDL/WPT support.

## Loading and execution

- Parser `<script type=module>` fetches dependencies without blocking parsing.
  Non-async roots execute after parsing, in document order with classic `defer`.
  Classic deferred resources now start fetching when discovered and hold replies
  until their ordered execution point. Async roots use the asynchronous queue. Dynamically inserted modules with
  async=false share an ordered-asap queue with classic scripts. Evaluation starts
  in insertion order; a suspended top-level await releases the queue. Source strings parsed into fragments stay inert.
- Native URL resolution accepts absolute HTTP(S), `/`, `./` and `../` specifiers.
  Bare names resolve through native import maps. File/data/node/credential URLs
  are rejected before transport; import.meta.resolve can return a non-HTTP URL
  string without IO. JSON import attributes are supported; CSS/Wasm module types,
  source/defer import phases, preload and workers remain open.
- Static and dynamic imports share one module map per realm/document. Identical
  requested URL/type pairs share fetch/compilation/evaluation and namespace identity.
  Query/fragment distinctions are retained. Cycles and duplicate/diamond imports
  use V8's actual module linker rather than source rewriting or global exports.
- `import()` returns an actual V8 promise, waits for graph/evaluation/TLA, resolves
  the namespace or rejects with the stored error. The resolver follows V8's
  evaluation promise reactions, including the leaf-to-root order when a
  dependency and its importer settle in the same microtask checkpoint.
  Syntax/link/runtime errors are kept in the map. Rook also retains failed fetch
  entries for the document.
- The broker supplies the final response URL after redirects. Descendants,
  `import.meta.url` and URL-like `import.meta.resolve` use that URL; inline roots
  capture document base URL. Classic script origins also carry their source URL
  so dynamic imports in external scripts resolve relative to that script.
- Module lexical declarations stay private; module `this` is undefined and
  `document.currentScript` is null. Classic script identity remains separate.
  Dynamic imports from classic code, eval and Function are covered by the owned
  oracle; full cross-world/referrer/ScriptOrModule/WebIDL semantics remain open.
- Top-level await suspends evaluation, not DOMContentLoaded/window load. A later
  module can begin while an earlier module awaits. Dynamic import promises still
  wait for evaluation. Timers/Fetch deliveries continue through the native event
  loop. Pending promises alone do not trigger a busy polling timer.

Follow the implemented paths in the [HTML script processing model](https://html.spec.whatwg.org/multipage/scripting.html)
and [end-of-parsing algorithm](https://html.spec.whatwg.org/multipage/parsing.html#the-end).
Broader task-source/global-error/unhandled-rejection reporting is incomplete;
module evaluation errors currently become bounded warnings. External element
load/error and syntax/runtime/await ordering have explicit Chrome reference cases.

## Import maps and JSON modules

Inline connected HTML script elements with exact `type=importmap` register native
maps in parser/insertion order, subject to the same script/CSP authority. Detached,
inert fragment and padded script types do not register. External import maps are
not fetched. `HTMLScriptElement.supports()` recognizes classic/module/importmap;
this does not imply full WebIDL or support for CSS modules.

Rust normalizes imports, longest matching scopes, URL/prefix rules, null blocks,
backtracking rejection and integrity URLs. Existing definitions win when maps merge;
new rules affecting an already successful resolution are ignored. Failed bare-name
resolutions may be mapped later. Map base URLs are captured at registration. V8's
native JSON parser plus own-property capture avoids page JSON.parse/getter poisoning.
Bare specifier keys retain UTF-16 units; URL conversion has its own scalar rules.
Malformed shape/normalized-state overflow rejects a map atomically with a bounded
warning; raw byte/count exhaustion is a fatal quota. Maps and resolution records
are document-local and reset on navigation/session close.

`with {type:"json"}` static imports and `import(url,{with:{type:"json"}})` use
native V8 synthetic modules with a default-only export. The JSON value is parsed
once with V8's intrinsic parser; object identity and mutations are cached in a
separate URL/type entry. Named exports and invalid JSON/MIME fail. Static module
requests with unknown import attribute keys reject with `SyntaxError` before
any descendant fetch. Recognized keys with unsupported types reject with
`TypeError`. Broker grants independently reject JSON mislabeled as classic
script. JSON bytes share existing script/resource budgets, CORS/SRI/TLS/redirect
checks and cancellation. Map integrity applies to the requested URL on actual
fetch, including descendants; it does not retroactively verify cached sources.
Nonempty explicit root integrity overrides a map entry. Integrity coverage remains
per listed resource, not a claim about all descendants.

Follow the implemented [import-map algorithms](https://html.spec.whatwg.org/multipage/webappapis.html#import-maps).
Full spec task/error reporting, WebIDL and module policy remain incomplete.

## Policy and bounds

Module requests always use CORS. The broker independently rejects a module request
labeled no-cors and refuses script grants for a header-policy-blocked document.
Module HTTP requests send the broker's tracked Origin; pages cannot serialize a
replacement Origin/Host/Cookie. Same TLS, all-answer DNS/private-IP/port/peer pin,
redirect, mixed-content, strict type-specific JavaScript/JSON MIME, UTF-8 and SRI checks apply.
Root integrity checks do not silently become descendant integrity checks. Full
credentials/cookies/referrer/CSP/COEP/ORB policy remains incomplete.

Native meta CSP is monotonic and conservative: pending source is not compiled
into new descendant requests after the policy blocks scripts, and prepared roots
are not executed. Late classic replies also recheck policy and retire their load
blockers; async/defer regressions cover both no-execution and no-load-hang. Navigation/close invalidates the old resource scope and drops
its module map/promises; late replies cannot populate the replacement realm.
The owned probes capture requests and check both no-execution and no-descendants.

| Bound | Value |
| --- | --- |
| External resource credits, classic + module combined | 16/document, deduplicated module URLs use one |
| Script source bytes, classic + module combined | 64 KiB/document |
| Charged classic preparations/new module sources | 64/document |
| Module map entries | 64/document, including inline roots and failed entries |
| Admitted module roots/import jobs | 128/document, including completed jobs |
| URL/specifier | 4,096-byte native URL bounds plus V8 string checks |
| Import maps / cumulative raw source | 16 / 64 KiB per document |
| Normalized map rules / estimated state | 1,024 / 256 KiB |
| Successful resolution records / estimated state | 1,024 / 256 KiB |
| Resource queue/deadline | Existing queue 64 / 10 seconds including queue |
| Aggregate load settle / script CPU watchdog | Existing 12 seconds / 3 seconds |

Canceled/rejected attempts do not refund lifetime credits. Source/graph/quota
limits are prototype policy, not hard process/native/ArrayBuffer/RSS/CPU caps or
final limits for general long sessions. A suspended TLA promise can remain pending;
no claim of a universal promise-completion deadline is made.

## FFI and handle lifetime

The pinned Rusty V8 module resolver, import-meta and synthetic JSON evaluation callbacks require
`v8::callback_scope!`. Runtime code denies unsafe, with three function-local
exceptions in [module_callbacks.rs](../crates/rook-runtime/src/module_callbacks.rs) for exactly those scope constructions.
All other workspace crates keep `unsafe_code=forbid`. All three bridges document V8's
live-handle/current-context/owning-thread contract and forward to safe Rust.
There are no raw pointer operations or IO in the bridges. RefCell borrows end
before V8 executes user code or converts exception objects. The isolate's module
slot is removed before module Global handles and the owning isolate are dropped.
This small FFI surface still needs independent review/fuzz/sanitizer coverage;
it is not an independently audited security boundary.

## Evidence and comparison

Run `scripts/check_modules.py` for 46 actual owned HTTP module contracts against
native MCP and fresh-profile Chrome 159.0.8154.59. JavaScript outputs agree in all
46. One transport difference is explicit: Chrome retries the owned 404 import,
while Rook keeps the failed module entry; request counts differ despite matching
TypeError results. It is not a shared-work or overall conformance claim.

`scripts/check_module_isolation.py` adds 44 native assertions for realm/session
isolation, private destinations, native CSP, unsupported inputs,
resource/root budgets, late source/CSP/navigation, forged globals, idle CPU,
watchdog and fresh-realm recovery. Independent no-CORS/header-policy grant checks
run as Rust unit tests. Bounded probes are not sustained fuzzing or a security audit.

Two additional corpora run through the same real HTTP/native MCP and fresh Chrome
harness: 49 import-map/order cases (48 shared outputs; Chrome ignores the owned
unpaired-UTF-16 bare-name keys while Rook keeps them distinct), and 24 JSON cases
(all JavaScript outputs agree; 23 share resource work). Chrome supports a CSS type
and fetches the owned JSON resource before MIME rejection; Rook rejects unsupported
CSS before transport. Both differences are explicit, not conformance or speed wins.
Use `--corpus benchmarks/import-maps.json` or `benchmarks/json-modules.json` with
separate `--output` paths. The isolation checker covers map/JSON reset, private/file
map destinations, count/normalized/resolution quotas and fresh-realm recovery.

The shared warm fixture uses fresh fixed-width URL prefixes/no-store and captures
all four HTTP resource requests per graph before eligibility. It loads a diamond, checks
one shared evaluation/live binding and uses native AI fill/click to update DOM.
Both Rook and pinned Obscura pass discovery. Full benchmark reports gate output,
latency/CPU/RSS/serial throughput per run; no discovery timing is a performance
claim. See WARM-BENCHMARKS.vi.md and BENCHMARKS.vi.md for retained measurements.

`python3 examples/modules.py artifacts/rook` serves owned fixtures and prints
`Hello Rook 1` after native AI control. Full goal remains active, including broader
HTML/DOM/modules/render/isolation/fuzz/release and real-site/Firefox/Chrome gates.

`python3 examples/mapped_modules.py artifacts/rook` serves a three-resource
import-map/JSON/SRI graph and prints `Hello Rook` after native AI fill/click.
The new warm profile captures all three requests but remains a correctness
diagnostic unless both engines return the required outputs.
