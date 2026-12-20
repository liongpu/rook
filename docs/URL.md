# Public URL and linked query parameters

Rook 0.55 adds public `URL` construction, component getters/setters,
`URL.parse` and `URL.canParse`. URL parsing, canonical fields and setter behavior
run in Rust; V8 wrappers retain private records and a live `URLSearchParams`
association. This lets page code build request/form targets and route through
History with a standard stringifier. The complete browser goal remains active.

```js
const target = new URL('/review', location.href);
target.searchParams.set('name', 'Rook');
target.searchParams.set('from', 'AI & Rust');
target.searchParams.sort();
history.pushState({name: 'Rook'}, '', target);
const response = await fetch(new URL('save', target), {
  method: 'POST', body: target.searchParams
});
```

A constructor without an explicit base does not consult the document. Invalid
syntax throws TypeError for construction/href assignment, returns null for
URL.parse and false for canParse. Argument coercion still runs in the specified
order and preserves author exceptions. Resource-limit errors are separate.

## Shared Rust parser and source identity

The existing pinned url2.5.9 package is now an explicitly maintained local fork,
shared by public APIs and broker resolution. No extra registry/native package,
FFI callback, unsafe bridge or duplicated parser is added. All 19 original
archive file digests and current bytes are in [url-source.json](../build/url-source.json).
The original MIT/Apache licenses remain in the vendored directory. Four original
patched-file copies remain in vendor/upstream-url-2.5.9.

The four source files correct relative special/non-special slash and backslash
handling, file path/root/drive/host preservation, opaque-path trailing encoding,
no-authority path serialization and component setters. Non-strict ASCII domain
parsing follows the URL Standard lowercase compatibility rule, including invalid
Punycode labels; forbidden domain bytes and numeric address parsing still apply.
Non-ASCII domains retain the pinned IDNA implementation. Lowercase borrowed ASCII
host data remains borrowed, avoiding an unconditional extra host allocation.
This is a maintained fork with update/review obligations, not unmodified upstream.

## Private bindings and query synchronization

URL getters/stringifiers use private captured state, even when page code shadows
public properties or replaces the global constructor. searchParams returns the
same wrapper; a reachable linked params wrapper also retains its URL owner.
href/search assignment refreshes its list; append/set/delete/sort
serialize its current list back to the URL, preserving unrelated components.
Existing iterators and forEach read the live list. Sort is stable in UTF-16 order.
Mutation candidates pass native byte/entry/output bounds before the private
URL/list commits. Reentrant author coercion happens before reading current state.

Constructor sequence iteration observes the supplied iterator once and bounds
outer/inner sequences. Record input includes enumerable symbol-key rejection,
USVString key collisions and getter ordering. `null` stringifies to `null=`;
undefined uses the empty default. Fetch recognizes the private params brand and
serializes the actual entries, without consulting a page-overridden toString.
URL and params remain unsupported platform objects for History state cloning.

## Authority and limits

Creating or editing a URL is data work. It does not navigate, load a resource,
change document URL/revision, update document.cookie, acquire storage or change
network grants. Only a subsequent native navigation/History/Fetch/form operation
uses its string, through existing broker policy. A parsed file/data/javascript URL
does not authorize loading that scheme. Numeric loopback spellings canonicalize
before the existing exact-origin development exception and SSRF checks.

```mermaid
flowchart LR
    U[URL and linked params] <--> R[Rust parser and codecs]
    U --> S[String passed to API]
    S --> H[Broker History checks]
    S --> N[Fetch / form / navigation broker]
    H --> D[Document URL and revision]
    N --> P[HTTP / TLS / origin / SSRF policy]
```

| Resource | Bound |
| --- | --- |
| URL input/base/canonical href | 64 KiB each |
| Successful URL constructions | 4096 per document |
| Native URL parse/check/set operations | 16384 per document |
| Cumulative native URL record output | 8 MiB per document |
| Params outer/inner sequence | 1024 entries/items |
| Form/params data | Existing 1024-entry/64 KiB native form bounds |
| Broker request URL | Existing stricter 4096-byte bound and supported-scheme policy |

The JS heap, native parsing/JSON and temporary candidate allocations remain
separate. These counters and watchdogs are not hard native RSS/CPU or retained
object limits. New document/realm creates fresh budgets and private maps.

Blob object URL registries, URLPattern, full WebIDL/proxy/realm behavior and
full URL/IDNA conformance remain open. This does not implement joint/cross-document
history, BFCache, broad framework compatibility, desktop or production release.

## Evidence and reproduction

Three complete unmodified WPT data sources are pinned at commit
34606f66d07b707f636765459aa6a9cf2ec165c1: 987 parser cases, three JavaScript
lone-surrogate cases and 284 setter cases. All standard expectations remain intact.
The original adapter exercises construction/canParse/parse and all declared fields
through native Rook MCP, Chrome CDP and Firefox BiDi. Rust JSON-only corpus tests
cannot decode lone-surrogate JSON; those three cases specifically run through V8.
This is a data-driven API adapter, not the complete upstream WPT harness/suite.

36 original API cases cover live bindings, iterators, reentrant coercion, brands,
UTF-16 order, getter/stringifier independence, poisoning and Fetch/History use.
Installed Chrome has 128 explicit standard-output differences in this combined
corpus, Firefox105. These are recorded separately with unchanged standard outputs;
Rook has no exception inventory. Differences never qualify as performance wins.

24 native authority/quota checks use actual HTTP servers and denied targets,
canonical loopback aliases, form bodies, synthetic metadata/session isolation,
idle unchanged refs and byte/object/operation/output budget recovery. The AI
example fills and clicks the URL builder, changes route with History, and submits
a real POST to /url-builder/save. Final formal results and performance belong in
[validation](VALIDATION.md); discovery outputs do not authorize benchmark claims.

```sh
python3 -O scripts/verify_url.py --check
python3 examples/url.py artifacts/rook
target/benchmark-env/bin/python scripts/check_url.py artifacts/rook
target/benchmark-env/bin/python scripts/check_url_isolation.py artifacts/rook
```

The benchmark preserves all 24 preceding task expressions and 40 HTTP body pins,
including the original 23/39 cohort, adding one URL/params/History task. It requires
identical declared output/configuration and actual successful pinned HTTP bodies
before metric eligibility; default mature-browser rendering/history/isolation and
public protocol work still differ. See [reference methodology](REFERENCE-BROWSERS.md).

## Recorded checkpoint

The final frozen build passes306 Rust tests,156 functional commands and51
post-clean checks. All3930 declared reference outputs pass; Rook1310/1310 match
the unchanged standard expectations, Chrome1182/1310 and Firefox1205/1310.
Reference exceptions remain explicit; this is not full WPT or WebIDL conformance.

Two complete independent25-task runs contain12,750/12,750 correct workflows and
150 clean browser/profile shutdowns. The new URL route task has p50/p95 in ms:

| Run | Rook | Chrome | Firefox |
| --- | --- | --- | --- |
| 1 | 3.831 / 4.532 | 10.329 / 14.438 | 10.515 / 14.630 |
| 2 | 4.012 / 4.713 | 12.905 / 17.548 | 11.060 / 15.304 |

Across the full corpus, Chrome comparisons are mixed for template-fragment-move
p95 and svg-mathml-namespaces throughput. The first run retains Rook/Chrome
p95 81.769/55.408ms on the former and throughput105.789/121.748 on the latter;
the second run reverses both directions. No outlier is discarded. CPU comparisons
exclude timers-fixed-settle, fetch-json-dom and html-character-references because
stable observations are incomplete. RSS is sampled summed process-tree RSS,
not PSS/physical footprint; default mature-browser rendering/isolation still differ.

Obscura also matches the new URL task: cold p50 Rook18.793/Obscura13.027ms.
The full cold suite is Rook875/875 and Obscura525/875 correct; Rook has lower
p50 on0/15 shared tasks. Two warm runs give stable lower Rook p50/p95 on4/6
shared profiles, higher throughput and lower CPU/RSS on6/6. Form-timer and
keyboard-timer latency directions are mixed. This is not an overall win.

The paired previous/new fresh-realm p50 is1.323/1.357ms; static-extract cold
p50 is19.258/18.971ms. The paired0ms-response startup track samples whole-tree
RSS17.453/18.672MiB. This nonisolated feature A/B does not isolate a single
change or establish statistical significance. Four unique startup slices total
1,163,128bytes. Cleanup removes2,886,606,962logical generated bytes, preserving
all source, latest binaries/evidence and unknown-path safety; target is absent.

The design follows the [URL Standard API](https://url.spec.whatwg.org/#api) and
[domain parser](https://url.spec.whatwg.org/#concept-domain-parser). Full WPT,
sustained fuzzing, hard quotas, independent security review, heap sandbox and
signed release/update gates are still required for the full goal.
