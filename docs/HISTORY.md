# Same-document history and route authority

Rook 0.54 adds original Rust same-document session history, V8 state cloning and
web-facing History/Location bindings. An application can change its route,
render from state, traverse back/forward in the same realm and submit a real
route-relative form through the network broker. This advances SPA support; it
does not establish framework, joint-history or full browser compatibility.
The complete browser goal remains active.

```js
history.pushState({page: 'details', selected: [1, 2]}, '', '/details#selected');
history.replaceState({page: 'details', selected: [2]}, '', '?tab=info');
addEventListener('popstate', event => render(event.state));
history.back();
```

`pushState` and `replaceState` clone their state, update the native document URL
and preserve the current DOM/realm. They do not dispatch `popstate` or
`hashchange`. Back/forward traversal is asynchronous through the existing bounded
private task/timer machinery; it restores state and dispatches `popstate`, then
performs root scroll restoration and the applicable `hashchange`. The private
state cache preserves identity during the current entry; traversing decodes the
saved state. Forward entries are discarded when a new branch is pushed.

Hash navigation from Location and native link activation uses the same history
and broker checks, without requesting a new document. Location exposes href,
origin, protocol, host, hostname, port, pathname, search and hash, plus
assign/replace/reload. Window and the current Document have unforgeable Location
accessors. Same-document root scroll restoration supports auto/manual; malformed
values are ignored. Location's empty hash setter retains an empty `#` in href.

## Native authority and freshness

Every served session, including a synthetic metadata-only load, sends a bounded
typed History request over a dedicated synchronous reply lane. The broker checks
the active generation, sequential token, exact previous URL and canonical
destination before acknowledging. The shared URL-rewrite predicate checks scheme,
username, password, host and port; HTTP(S) can then change path/query/fragment.
This is stricter than checking an origin string or URL prefix alone.

After acknowledgement, the Rust host commits the candidate entry list and URL.
Existing cookie grants follow the current path and new resource/Fetch permits
capture the current document URL. Already-dispatched permits keep their original
source. A same-document update never creates a cookie/storage grant for injected
metadata, nor authorizes another origin. Invalid realm replies revoke the whole
resource scope; in-flight work keeps the invalidated active flag. Reset cancels
resource IO before dispatch but lets synchronous old-realm metadata RPCs finish
before its FIFO reply. The reply expires that narrow drain window, even when
a malformed worker reports valid=true. The standalone
offline page runner can change its local metadata with no broker or origin grants.

Every accepted history URL/state commit advances the native document revision.
An idle timer can therefore expire AI refs and PNG activation authority even if
it changes no DOM node. Immutable PNG chunks remain readable with their original
capture revision; activation separately checks the current revision/view. A
fresh snapshot/capture is required for a new action. History, source URLs and
these checks do not consult page-overridden Document/Location getters.

State bytes remain inside the worker. V8's versioned serializer/deserializer
preserves cycles, shared references, built-in collections, typed buffers and
UTF-16 data. No Rust DOM borrow is held while serialization can invoke author
getters. Private captured brand checks reject unsupported platform objects
without using page constructors, prototype predicates or a mutable globalThis
binding. Author getter exceptions retain their identity. Shared buffers and Wasm
modules are rejected for history storage; there is no transfer/host-pointer lane.
This is not a complete StructuredSerializeForStorage/structuredClone implementation.

## Bounds and missing behavior

| Resource | Bound / behavior |
| --- | --- |
| Entries | 256; preserve the initial entry, evict the oldest following entry |
| Serialized state | 64 KiB per entry |
| Retained URL/state bytes | 1 MiB per document |
| Accepted URL/state updates | 4096 per document |
| Destination | 4096 UTF-8 bytes, canonical URL and component rewrite restriction |
| Synchronous reply | One queued delivery; generation/token checked; 150 ms deadline |
| Traversal scheduling | Existing 128 active / 4096 lifetime timer/task bounds |

Candidate lists, V8 serialization and deserialization require temporary native/JS
allocations. These bounds and the existing execution watchdog are accounting and
deadline controls, not hard native RSS/CPU limits. Platform serialization such as
DOMException, DOM geometry, Blob and File is unsupported and fails conservatively.

Fresh document navigation creates a new realm and resets this history. Joint
JavaScript session-history traversal, reload state preservation, BFCache, durable sessions,
frames/windows and the Navigation API remain open. The current task source and
root restoration do not implement all browser scheduling, fragment-anchor,
nested-scroll, user-state or focus restoration. Full Location URL-setter/WebIDL
edge cases and broad SPA compatibility remain necessary. The following0.55
checkpoint adds the public [URL interface](URL.md); it does not complete these
history/navigation requirements.

## AI document history

The local AI broker keeps up to 64 committed document entries per session.
`rook_history` and the NDJSON `history` method return the current zero-based
index and available relative offsets. Pass a nonzero `delta` to traverse to an
available entry. A successful traversal returns the new page and updated index.

```json
{"id":2,"method":"history","params":{"session":"<session>","delta":-1}}
```

Traversal performs a fresh HTTP(S) GET, revalidates redirects, and creates a new
realm with the session's current cookies and origin storage. Old refs, cursors
and frame captures expire. A failed fetch leaves the page unloaded and preserves
the history cursor for retry. Invalid offsets and unavailable entries return an
error before touching the current page. A new committed visit from an older
entry discards the forward branch.

The broker stores the canonical fetched address, up to 4096 UTF-8 bytes per
entry. One completed AI operation records its final document. HTTP redirects
and automatic page navigations during that operation resolve to the terminal
document. Form POST and injected HTML occupy an entry with no replay address or
body. The history cursor can jump over those entries. This path reloads the
document and its resources. DOM and form state, nested scroll restoration,
BFCache, and joint traversal through JavaScript History remain future work.

### Root scroll restoration

When leaving a retained GET document, the worker hands its native root offset
to the broker in the existing reset reply. This captures scroll changes made
while the client was idle. The broker associates the offset with that document's
entry and sends it back only when traversal fetches the same final URL. The
fresh realm restores both axes after document loading completes, using the
native scroll bounds of the new layout. If either document sets
`history.scrollRestoration = "manual"`, the page controls its own scrolling.

A restored camera is used by geometry, hit testing and new PNG captures. Prior
document refs and frames expire as usual. The broker retains at most one point
per replayable entry. A changed redirect starts with the destination's own
camera. The restoration action has no JavaScript or network authority of its own.

```sh
target/benchmark-env/bin/python -B scripts/check_history_scroll.py target/release/rook \
  --live --references --output reports/history-scroll/functional.json
```

```sh
target/benchmark-env/bin/python -B scripts/check_document_history.py target/release/rook \
  --live --references --output reports/document-history/functional.json
```

The reference check compares URL and heading after native back/forward on Rook,
Chrome CDP and Firefox BiDi. It records HTTP request counts separately because
the engines can restore documents through different paths.

The paired MCP benchmark checks equivalent URL, title, heading and all four GET
requests against the pinned Obscura v0.2.9 build. It measures latency, process
tree CPU and sampled RSS, and serial throughput with already initialized sessions.

```sh
target/benchmark-env/bin/python -B scripts/benchmark_document_history.py \
  --rook target/release/rook --output reports/document-history/benchmark.json
```

## Evidence and reproduction

The owned corpus has 50 cases across Rook MCP, Chrome CDP and Firefox BiDi.
Two getter-exception identity differences in installed Firefox162 are recorded
separately: Rook and Chrome retain the thrown exception, while Firefox reports
DataCloneError. These two are not shared performance outputs. The common suite
includes clone graphs/coercion, current URLs, async events, same-realm traversal,
root restoration, prototype/global poisoning and unforgeable properties.

40 native integration checks cover six forged worker IPC modes and one FIFO drain probe, scope revocation,
idle refs/frame activation, cookie/Fetch/script/form provenance, parser-head
history, quotas and recovery. Negative discovery evidence includes the reproduced
invalid-realm scope bug and accepted idle stale ref before fixes. A mistaken new
test demanding immutable PNG chunk reads fail was corrected to test activation,
without changing chunk delivery semantics. A controlled cookie cleanup Path was
also corrected to match the cookie's default path. Final validation is separate
from these diagnostics.

```sh
python3 examples/history.py artifacts/rook
target/benchmark-env/bin/python scripts/check_history.py artifacts/rook
target/benchmark-env/bin/python scripts/check_history_isolation.py artifacts/rook
```

The benchmark retains all 23 previous tasks and their 39 dependency pins, adding
one route/state/DOM task and its document. The complete 24-task corpus runs against
pinned Obscura0.2.9 and native Chrome/Firefox references. Equivalent declared output
and required HTTP bodies precede metric eligibility; this does not equate their
rendering, history or security implementations. See [reference methodology](REFERENCE-BROWSERS.md),
[validation](VALIDATION.md), [History outputs](../reports/latest/history-correctness.json)
and [authority checks](../reports/latest/history-isolation.json).

## Recorded checkpoint

The frozen 0.54 build passes 301 Rust tests, 152 functional commands and 49
post-clean checks. All 150 History outputs match their declared reference
expectations; standard expectations match Rook50/50, Chrome50/50, Firefox48/50.
Two independent 24-task navigation/evaluate runs contain 12,240/12,240 correct
workflows and 144 clean browser/profile shutdowns. Per-metric coverage gates
and mature-browser implementation differences still apply.

For the new route task, each independent run gives the following p50/p95 in ms:

| Run | Rook | Chrome | Firefox |
| --- | --- | --- | --- |
| 1 | 3.704 / 4.042 | 9.890 / 15.396 | 11.808 / 26.654 |
| 2 | 3.786 / 4.324 | 10.852 / 15.527 | 11.569 / 42.268 |

Obscura does not produce this task's expected output, so it has no comparative
History score. In the shared Obscura cold corpus, Rook has lower p50 on only
1/14 tasks: dynamic-inline-ordered16.698 vs16.782ms. That small single-run
difference is not evidence of a stable cold-start improvement.

This feature checkpoint is not a speed optimization. The previous/new native
fresh-realm A/B p50 is1.017/1.055ms; static-extract cold p50 is15.220/15.567ms.
The paired 0ms-response startup track has sampled whole-tree RSS17.031/19.203MiB.
These nonisolated observations retain costs and outliers; they do not isolate
the causal cost of any single History change. Full samples are in validation
and the paired reports. Four unique embedded startup slices total1,144,208bytes;
2,138,926,213logical generated bytes were removed with no unknown paths deleted.

The behavior is informed by the [HTML history and Location algorithms](https://html.spec.whatwg.org/multipage/nav-history-apis.html#the-history-interface)
and [structured serialization](https://html.spec.whatwg.org/multipage/structured-data.html#structuredserializeinternal).
These owned tests are not full WPT/Test262, sustained fuzzing, an independent
security audit or production-release proof.
