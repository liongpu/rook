# Isolated iframe sessions

Agent and MCP sessions load eligible iframe elements automatically. The broker
can start an eager frame's document request while the root parser waits for a
resource. An eligible child can also execute scripts while the root is waiting
for a parser-blocking external script or stylesheet. Frames with `loading="lazy"`
wait for an intersection with the native viewport and its clipping boxes.
The agent discovers inserted, removed and changed frames at controller
boundaries. Parent responses report fresh loads under `iframe_loads`, with
a child session on success or an error if embedding fails. A successful load
can have its own `iframe_loads`, whose node IDs refer to that child document.
Independent eager siblings fetch documents and run their initial page loading
and blocking subresources in parallel. The broker validates each sibling as
its document arrives, then lets that worker start loading while other
responses are outstanding. It checks the owner again before following a
navigation requested by that document and before publishing the session.
Each level publishes its siblings in discovery order before starting
descendants.

Use `automatic_frames:false` on `session.create` or `rook_session_create`
for manual attachment. The four-session broker limit includes automatic
workers. A newly requested session can reclaim an unclaimed automatic child.
Direct client use of a child claims its slot and the slots of its attached
ancestors. Closing or retiring a session revokes its entire attached subtree.
On navigation, the old subtree loses its network and storage grants before the
broker requests the replacement document. The broker signals each worker and
reaps the whole subtree within the operation. Requests already on the wire can
finish under their original transport deadlines.
Automatic discovery
considers up to 16 candidates per parent and makes up to 32 attempts over a
parent document's lifetime. A failed target is reconsidered when its native
source changes. Lazy loading uses the immediate parent's native viewport and
clipping boxes. Visibility across the full ancestor chain and idle discovery
without controller operations remain open.

## Early iframe requests during parsing

During the initial load, the worker reports connected eager iframes already
present in the native DOM. The broker can start their document requests
alongside a parser-blocking script or stylesheet. The last report at the
iframe load gate also admits requests after `DOMContentLoaded`, while the
broker reads the iframe geometry and prepares the sandboxed workers. It
applies the ordinary parent CSP, URL, DNS, peer, TLS, redirect and response
embedding checks. The requests omit cookies and discard Set-Cookie.

Early requests share three broker reservations, bounded further by the free
session slots at the start of that navigation. Earlier eligible inline frames
count towards that session capacity. A fetched root or a single child with a
validated owner binding can start this work from its parser. Lazy candidates
and `srcdoc` fallback URLs use the ordinary attachment path. Sibling batches
reserve capacity for their own attachments and discover descendants after
publication. A child started speculatively uses its actual frame depth and
can discover descendants once admitted.

The broker keeps each result attached to that document, node, and exact source
signature. After the parser resumes, changed sources cancel their old work.
An on-wire response can finish, and a canceled request cannot start its next
redirect hop. When the ordinary attachment path revalidates the binding, it
uses the checked response once. A sandboxed worker is started and verified
before any document bytes are loaded.

While a parser-blocking script or blocking stylesheet is pending, the broker can recheck a
connected eager iframe against the suspended native owner and prepare its
sandboxed worker during the document GET. The worker can initialize a V8 isolate
under its existing resource budget while the response is outstanding. The
broker checks the owner and the embedding policy before the worker receives
document bytes, then gives the child the native viewport and the existing
script policy. The child receives no cookie or storage grant. Ordinary
attachment can reuse the prepared worker if the parent resumed in the meantime.
The broker holds the session privately until the attachment checks succeed and
synchronizes the viewport after further parent changes. A superseded or
unadmitted worker is killed and reaped.
Navigation requested by the child and owner-side `load` delivery follow the
normal guarded attachment path.

During a stylesheet wait, the broker wakes the worker's numbered document wait
when a child fetch completes. The worker also yields when the native iframe
targets change, a classic script needs a reply, or the parent reaches its
iframe load gate. This lets the broker retire an obsolete child and consider
its replacement while the stylesheet is still outstanding. For a nested
owner, the broker rechecks the live ancestor chain before requesting the
grandchild, preparing its worker and starting its document. The checked
embedding policy includes all ancestor origins for CSP, mixed content and
X-Frame-Options. Discovery starts from elements already materialized by the
parser. [CSP frame-ancestors](https://www.w3.org/TR/CSP3/#directive-frame-ancestors)

## Load events

Managed iframe elements emit a trusted, non-bubbling `load` event. Eager
attachments completed during initialization notify the owner after
`DOMContentLoaded` and before its window `load`. Nested completion travels
from the innermost document outward. Loading a new document in an attached
child emits another element event. An eligible lazy frame can load after the
owner's window event, which fires once per document.

The worker compares the current native target and its source signature with the
broker notification immediately before dispatch. Detached and superseded
targets receive no event for the old load. An admitted request that fails policy
or transport receives the same element event shape as a successful request.
The trusted AI API still reports the failure reason in `iframe_loads`. Page
code can dispatch an ordinary synthetic event, which has `isTrusted` set to
false. Redispatching a previously trusted event also clears that flag.

A handler can replace the source or navigate its document. Child sources are
rescanned within the existing automatic attempt budget, and requested page
navigation still runs through the broker. AI replies capture the DOM after
the lifecycle work. Manual attachment mode keeps its explicit controller
semantics. Independent progress while the controller is idle and exact
ordering between independent sibling events remain open. The session budget can defer a frame past
the parent window event. `about:blank` dispatches at the managed load boundary.

Read the parent snapshot and select the current HTML iframe ref. Call
`rook_open_frame` with the parent `session` and `ref`. The native NDJSON
method is `open_frame`. It reuses an existing child in automatic mode and
returns the child `session`,
`parent_session`, the child viewport and its page snapshot. Supply
`capture_snapshot:false` to get the same page metadata and request fresh child
refs later. Opening a child leaves existing parent refs usable until a page
change or a subsequent snapshot revokes them. Child
refs work only with the child session. Use that session to open the next nested
frame. A root and three nested descendants fit within the four-session budget.

```json
{"session":"<parent-session>","ref":"<current-iframe-ref>"}
```

Use the child session for wait, fill, click, extract and the other native page
actions. Its initial viewport comes from the parent's iframe content box,
rounded to CSS pixels. A parent navigation or close retires attached workers.
Rook revalidates the binding before returning an opened child and on each
child action. A frame removal, changed source or change to sandbox presence revokes the
binding when observed. A stale child at capacity can be reaped to free a slot.
The four-session budget includes the parent and all attached children.

The browser reads the source from its native HTML DOM. `srcdoc` takes
precedence and is bounded to 64 KiB before IPC framing. A missing or blank
source opens `about:blank`. Other sources resolve against the parent's HTML
base URL. Remote sources require a parent fetched by the broker. At each
HTTP/HTTPS hop the broker applies the parent's enforced CSP source lists,
mixed-content rules and its normal DNS, IP, TLS and redirect policy. The child
response must pass its own `frame-ancestors` or applicable X-Frame-Options
check against every ancestor, including the root. A sandboxed ancestor is
treated as opaque for that check. An initial frame source equal to an ancestor's
document URL with the fragment removed is rejected before fetching.
Source matching supports literal hosts and origins, HTTP/HTTPS
schemes, `'self'` and `*`. More complex expressions can be denied. Meta CSP
and inherited CSP for inline documents are conservatively rejected.

Every child runs in a separate sandbox worker. Initial fetches omit cookies
and ignore Set-Cookie. The child realm receives neither a cookie grant nor
Web Storage from the broker. Any HTML sandbox attribute disables child page
scripts and form navigation for that branch. Trusted-client evaluation remains
available.
For ordinary HTTP/HTTPS attachment, the broker can fetch while the new child
worker finishes preparation. Guardian registration precedes that request.
Bootstrap checks must finish before the worker receives document bytes,
including when the broker already has an early response.
An attached session supports HTTP/HTTPS navigation from the AI client,
within-frame links, Location changes and bounded GET/POST form submissions.
The child keeps its session ID and viewport while each loaded document gets a
fresh realm and fresh refs. Use `history` on the child to revisit its own
retained GET entries. POST and inline entries cannot be reopened by GET.
Navigation leaves the parent URL, document and history intact.

The broker reuses the owner's embedding policy for each navigation, including
the redirect chain and any subsequent document-triggered navigation. It checks
the owner before following child navigation, after a fetch and before
publishing the new document. A request already on the wire can finish before
detachment is observed. Its document is discarded when the binding is stale.
A blocked destination retires the old realm and the attached session can
recover by navigating to a permitted URL. A fetched owner is required for all
remote child navigations. Form submissions are conservatively disabled in
sandboxed children and under enforced CSP. Links to a parent, top-level
context, named context or new window are not followed. Trusted HTML load
cannot replace an attachment.

## Parent PNG and point input

`rook_render_png` includes eligible loaded children in the parent's
screenshot. A child worker exports a transparent RGBA surface as
PNG through bounded private chunks. The parent's native painter draws it
inside the iframe content box, under overlapping content and within the
parent's clipping and scrolling. The last opened, loaded attachment supplies
the surface for an element. Rook composes nested surfaces from the innermost
document outward. Private composition preserves each session's public PNG
handle. The original PNG stays immutable after either document changes.

Call `rook_click_at` with the parent frame handle. A hit on an embedded
content box maps to the child's captured viewport. The child validates its
own revision and viewport before dispatch and returns its usual page response
with its immediate `parent_session`. Coordinates pass through each captured
content box before reaching the deepest hit. A hit on an overlay or iframe
border stays in the document that painted it. A changed or closed child
requires a fresh parent capture.

By default an attached child follows the current content-box size of its
iframe. The broker synchronizes dimensions before child page operations or
composing a visible frame. It reuses the existing child document and native
viewport machinery, including CSS reflow, `resize` and media query change
events. Unchanged dimensions emit no new events. A frame with no usable
content box keeps its last viewport until layout supplies a usable size.
Explicit `rook_set_viewport` on a child selects a manual viewport for that
session. Composition scales a manually sized child's pixels into its parent
content box. Viewport changes revoke old refs and point input. Captured PNG
bytes remain readable at their original dimensions.

Composition uses at most three descendant surfaces and 4,194,304 descendant
pixels across the whole tree per capture. The root also has its own capture
and paint limits.
The broker transfers pixels without DOM references or storage authority.
The same renderer handles manually attached and automatically loaded
children. Parent-relative subresources in srcdoc, shared origin contexts, and
joint history remain open.

## Window messages

`iframe.contentWindow`, `window.parent`, and `window.top` expose message
endpoints. In the local realm, `window.frames` aliases the window, `length`
counts connected HTML iframes in the document tree, and numeric keys follow
their current DOM order. Indexed children share identity with their element's
`contentWindow`. Moving an iframe can expose a compatibility difference.
Chrome 159 and Firefox 162 placed the moved frame last in the tested
sequence. Rook uses the tree order in the HTML algorithm.
[HTML Standard child navigables](https://html.spec.whatwg.org/multipage/document-sequences.html#document-tree-child-navigables)
The endpoints can send `postMessage` and serve as `MessageEvent.source`.
Messages between a top window and nested descendants use the same broker as
direct and local messages. A nonadjacent event source permits replies from
the receiving document to the sending document. Navigating either document
revokes that endpoint. [HTML Standard Window and WindowProxy](https://html.spec.whatwg.org/multipage/nav-history-apis.html#the-windowproxy-exotic-object)
Reading a remote endpoint's `document` raises `SecurityError`, and
`iframe.contentDocument` returns null.

The broker gets both origins from document navigation state, checks the
target origin at delivery, and revalidates the frame binding. The default
target origin is same-origin. Explicit URL target origins are normalized and
`*` reaches any origin on the bound endpoint. Opaque origins are reported as
`"null"`. A change to the owner document or the iframe's source invalidates
queued work for the previous binding.

The worker checks the current owner URL, attached HTML element, resolved
source and sandbox attribute directly against the binding. The check reads
native DOM state and returns one result. It rejects a pending navigation and
leaves the navigation available for the broker to follow. The broker checks
shared sender and recipient ancestry once per message delivery.

Each receiving realm reconstructs a validated data graph. Graphs preserve
references and cycles for arrays, objects, Map and Set, as well as dates,
regular expressions, BigInt, UTF-16 strings, and copied buffers and views.
A document can send up to 64 messages, with 8 KiB per graph and a combined
128 KiB graph budget. Transferables, MessagePort, shared frame DOMs,
cross-window indexed lookup, and named or enumerated window properties remain
open.
[HTML Standard window messaging](https://html.spec.whatwg.org/multipage/web-messaging.html#crossDocumentMessages)

Scripts can post during an initial child load. After attachment, messages
wake a pending agent wait or an idle macOS broker. The MCP and NDJSON
transports wait on stdin and a coalesced browser notification together. A
partial client line stays buffered while the broker delivers messages in
bounded batches. The broker can attach a replacement iframe and revoke its
old worker when a message handler changes the source while the client is idle.
A manual iframe needs an opened session to participate.

```sh
target/benchmark-env/bin/python scripts/check_iframe_open.py target/release/rook --references --live --output reports/iframe-open.json
target/benchmark-env/bin/python scripts/check_automatic_iframes.py target/release/rook --references --live --output reports/automatic-iframes.json
target/benchmark-env/bin/python scripts/check_nested_iframes.py target/release/rook --references --live --output reports/iframe-nested.json
target/benchmark-env/bin/python scripts/check_parallel_iframes.py target/release/rook --references --output reports/iframe-parallel.json
target/benchmark-env/bin/python scripts/check_iframe_lifecycle.py target/release/rook --references --live --output reports/iframe-lifecycle.json
target/benchmark-env/bin/python scripts/check_iframe_parser.py target/release/rook --references --live --output reports/iframe-parser.json
target/benchmark-env/bin/python scripts/check_iframe_execution.py target/release/rook --references --live --output reports/iframe-execution.json
target/benchmark-env/bin/python scripts/check_iframe_stylesheet.py target/release/rook --references --live --output reports/iframe-stylesheet.json
target/benchmark-env/bin/python scripts/check_iframe_prepared_worker.py target/release/rook --output reports/iframe-prepared-worker.json
target/benchmark-env/bin/python scripts/check_iframe_messages.py target/release/rook --references --output reports/iframe-messaging.json
target/benchmark-env/bin/python scripts/check_iframe_idle_messages.py target/release/rook --references --output reports/iframe-idle-messages.json
target/benchmark-env/bin/python scripts/check_iframe_window_routing.py target/release/rook --references --output reports/iframe-window-routing.json
target/benchmark-env/bin/python scripts/check_iframe_navigation.py target/release/rook --references --live --output reports/iframe-navigation.json
target/benchmark-env/bin/python scripts/check_iframe_composition.py target/release/rook --references --live --output reports/iframe-composition.json
target/benchmark-env/bin/python scripts/check_iframe_reflow.py target/release/rook --references --live --output reports/iframe-reflow.json
target/benchmark-env/bin/python scripts/benchmark_iframe_composition.py --rook target/release/rook --output reports/iframe-composition-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_composition.py --workflow reflow --rook target/release/rook --output reports/iframe-reflow-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --rook target/release/rook --output reports/iframe-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow navigation --rook target/release/rook --output reports/iframe-navigation-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow nested --rook target/release/rook --output reports/iframe-nested-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow siblings --rook target/release/rook --output reports/iframe-parallel-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow staggered-siblings --rook target/release/rook --output reports/iframe-staggered-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow parser-overlap --rook target/release/rook --output reports/iframe-parser-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow parser-execution --rook target/release/rook --output reports/iframe-execution-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow stylesheet --rook target/release/rook --baseline /path/to/previous/rook --output reports/iframe-stylesheet-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow prepared-worker --rook target/release/rook --output reports/iframe-prepared-worker-benchmark.json
target/benchmark-env/bin/python scripts/check_nested_frame_prefetch.py target/release/rook --references --output reports/iframe-nested-prefetch.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow nested-prefetch --rook target/release/rook --baseline /path/to/previous/rook --output reports/iframe-nested-prefetch-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow messaging --rook-only --rook target/release/rook --output reports/iframe-messaging-benchmark.json
target/benchmark-env/bin/python scripts/benchmark_iframe_session.py --workflow window-routing --rook-only --rook target/release/rook --output reports/iframe-window-routing-benchmark.json
```

The reference check compares the title, initial viewport and form result with
Chrome and Firefox. The Obscura v0.2.9 benchmark compares the child form's
semantic outputs and HTTP transcript. It records wire work and the cost of
starting and reaping Rook's child worker. Its results cover this workflow only.

## macOS arm64 measurements

Two runs in opposite engine and delay order used commit `fe43412`. Each
engine completed 86 correct workflows per delay in each run, including one
warmup, 30 timing trials, five separate RSS trials and five throughput batches
of ten workflows. The delay applies independently to each of the two HTTP
responses. RSS is the median of sampled process-tree peaks. CPU includes
waited descendants. The ranges below span the two runs.

| Delay per response | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 20.8 to 23.2 | 23.7 to 25.5 | 18.2 to 19.9 | 48.7 to 49.3 | 44.6 to 45.8 |
| 0 ms | Obscura | 7.8 to 8.5 | 8.9 to 9.6 | 7.3 to 8.0 | 27.1 to 27.9 | 128.0 to 131.4 |
| 25 ms | Rook | 75.4 to 76.2 | 84.4 to 84.5 | 27.3 to 30.0 | 48.6 to 49.4 | 13.0 to 13.1 |
| 25 ms | Obscura | 73.4 to 74.8 | 83.0 to 83.2 | 11.9 | 27.9 to 28.8 | 13.0 to 13.5 |

Before the worker preparation overlap, Rook's 25 ms p50 was 97.6 to 99.1 ms
on commit `b31f492`. Rook spent more CPU and RSS than Obscura in both
configurations. Rook sent six MCP calls per workflow including child
retirement and Obscura sent five. The comparison requires matching DOM
outputs, child and parent destinations, and cookie-free GETs. The viewport
reference comparison used Chrome and Firefox separately.

### Child link and redirect

Two runs of commit `ba97bfd` compared a click through a relative link and a
redirect. Each engine completed all 86 workflows per delay and run. The four
GETs, final child path, title and heading, parent path and original iframe
source matched. The 25 ms delay applied to each of the redirect and destination
responses. Rook used five MCP calls including child retirement. Obscura used
four calls, including an evaluation that waited for the child load event.

| Delay per transition response | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 25.7 to 27.4 | 35.1 to 48.6 | 21.5 to 22.9 | 50.4 to 50.7 | 40.6 to 43.1 |
| 0 ms | Obscura | 11.4 to 12.0 | 17.6 to 25.6 | 10.4 to 10.9 | 31.0 to 31.1 | 98.9 to 103.3 |
| 25 ms | Rook | 98.9 to 101.0 | 110.6 to 110.9 | 31.4 to 32.0 | 49.3 to 50.4 | 9.9 to 10.1 |
| 25 ms | Obscura | 78.6 to 79.0 | 86.0 to 87.6 | 15.8 to 15.9 | 29.0 to 31.1 | 12.3 to 12.7 |

Obscura had lower latency, CPU and sampled RSS and higher throughput in
both link runs. A separate
form-workflow regression run on the same build produced matching outputs
and HTTP transcripts at both delays.

### Warm parent screenshot with two attached frames

Commit `6d8907a` captured the 320 by 180 viewport after loading two child
documents. All three engines matched the sampled parent and child pixels,
and all 85 measured captures per engine matched their verified PNG digest.
The timing track measured native capture, transfer and validation. The CPU
track covered owned browser process trees. RSS summed sampled resident memory
across those trees, including shared resident pages reported for each process.

| Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Captures/s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rook | 1.60 | 2.27 | 1.32 | 74.06 | 814.10 |
| Chrome | 31.33 | 42.44 | 4.42 | 1152.33 | 26.16 |
| Firefox | 1.48 | 3.43 | 1.80 | 1810.48 | 779.89 |

The pinned Obscura no-render artifact exposes semantic browser actions.
Its separate child-link regression matched all 172 workflows per engine
across the two delay configurations.

### Automatic child loading

Commit `facefbe` measured the child-link workflow twice, reversing engine
and delay order. All 86 workflows per engine, delay and run matched the
child document, unchanged parent path and four HTTP GETs. The harness
verified that `rook_open_frame` reused the automatically loaded child in
each trial. The ranges below span the two runs.

| Delay per transition response | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 22.3 to 23.3 | 24.3 to 25.9 | 19.3 to 19.8 | 49.5 to 50.1 | 41.3 to 43.6 |
| 0 ms | Obscura | 10.1 to 10.2 | 11.0 to 11.9 | 9.3 | 29.3 to 30.0 | 97.0 to 103.7 |
| 25 ms | Rook | 100.3 to 102.5 | 109.7 to 110.9 | 31.8 to 32.4 | 49.6 to 50.6 | 9.9 to 10.2 |
| 25 ms | Obscura | 77.4 to 79.3 | 83.1 to 86.8 | 15.2 to 15.4 | 30.0 to 30.3 | 12.4 to 12.5 |

The form workflow also matched for 86 trials per engine and delay. A separate
automatic-loading fixture matched Chrome and Firefox on eager, inline and lazy
child content. The lazy threshold itself was tested against Rook's viewport.

### Nested iframe button activation

Two runs at `550c846` reversed engine and delay order. Both engines completed
all 86 workflows per delay and run with the same three cookie-free HTML GETs,
authored title text, document paths and button state. Rook issued six MCP calls,
including descendant-session retirement. Obscura v0.2.9 issued two, using page
evaluation to reach the nested document and activate its button. The title
element text matched. An untimed probe found that Obscura's nested
`document.title` was empty on this fixture. The timing contract reads the title
element in both engines. The optional response delay applies to each of the
three documents, and the RSS sampler required all four Rook processes.

| Delay per response | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 39.7 to 42.4 | 42.4 to 53.9 | 35.1 to 36.9 | 70.5 to 71.8 | 24.4 to 24.7 |
| 0 ms | Obscura | 9.9 | 10.6 to 11.3 | 9.3 | 29.1 to 29.2 | 109.5 to 112.0 |
| 25 ms | Rook | 116.6 to 117.7 | 126.6 to 128.5 | 51.9 to 54.1 | 70.6 to 71.1 | 8.47 to 8.51 |
| 25 ms | Obscura | 109.2 to 110.5 | 117.1 to 118.9 | 15.1 to 16.2 | 29.9 to 30.3 | 8.52 to 8.57 |

Chrome and Firefox separately matched nested PNG pixel samples and the routed
click result. Rook's checks also covered reflow through an intermediate
viewport, local lazy loading, full-chain embedding policy, subtree retirement
after idle removal, and an HTTPS document loaded at the second iframe level.

### Blocking scripts in sibling iframes

Commit `abec45e` measured a root with two eager iframe documents. Each child
executes a different blocking external script that writes a known DOM value.
Every engine and version matched the two DOM values and five cookie-free HTTP
requests in all 86 workflows per delay and run. The 25 ms delay applies only
to each script response. Two Rook version A/B runs and two separate Obscura
runs reverse engine and delay order. Each row shows the range across its two
runs. CPU and RSS cover the complete engine process trees.

| Script delay | Comparison | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook A/B | Rook previous | 25.8 to 29.4 | 28.2 to 32.1 | 32.8 to 36.7 | 68.2 to 68.8 | 34.6 to 37.5 |
| 0 ms | Rook A/B | Rook current | 23.7 to 26.8 | 24.9 to 28.3 | 34.0 to 36.8 | 68.8 | 38.2 to 39.2 |
| 25 ms | Rook A/B | Rook previous | 102.0 to 104.1 | 111.3 to 115.4 | 44.9 to 45.1 | 69.0 | 9.29 to 9.47 |
| 25 ms | Rook A/B | Rook current | 66.1 to 67.1 | 76.8 to 77.8 | 47.4 to 47.6 | 69.0 to 69.3 | 15.01 to 15.10 |
| 0 ms | Obscura pair | Rook current | 26.2 to 26.9 | 28.6 to 30.4 | 36.1 to 36.7 | 68.8 to 68.9 | 39.0 to 41.7 |
| 0 ms | Obscura pair | Obscura v0.2.9 | 9.9 to 10.8 | 11.1 to 17.9 | 9.0 to 9.8 | 29.4 to 29.8 | 105.1 to 111.7 |
| 25 ms | Obscura pair | Rook current | 71.5 to 73.9 | 79.8 to 82.4 | 52.6 to 53.4 | 68.3 to 68.8 | 14.9 to 15.4 |
| 25 ms | Obscura pair | Obscura v0.2.9 | 77.0 to 78.9 | 84.0 to 86.3 | 13.7 to 14.0 | 29.8 to 30.0 | 12.5 |

The paired Obscura runs show a Rook latency and throughput advantage for
this fixture at 25 ms. Obscura uses less CPU and RAM at both delays and has
lower latency with 0 ms of added delay. The Rook A/B and Obscura pair were
measured separately. One A/B run of the nested-button workflow measured median
subtree close time of 5.14 to 2.82 ms with 0 ms response delay and 7.22 to
3.83 ms with 25 ms response delay, from the previous to the current build.

An untimed gate held each script response until both requests arrived. Rook,
Chrome and Firefox completed it. The previous Rook build failed only the
overlap assertion on that fixture. A second gate released a held response
in an old nested document while a root replacement was pending. The previous
build issued the follow-up request, and the current build retired the subtree
before the replacement request. A detached child also failed to publish a
session or follow its requested navigation, while its sibling stayed usable.

### Load lifecycle and sibling regression measurements

Commit `d201b98` matched Chrome and Firefox on the tested load sequences for
nested, replaced, policy-denied and lazy iframes. The native checks also
covered event trust on redispatch, removal while loading, an iframe handler
that navigates its owner, the first AI snapshot, and an HTTPS child. Obscura
v0.2.9 completed the nested fixture's three document requests. Its element
handlers ran after the respective window events and saw `isTrusted` set to
false. The previous Rook build produced no element events on that fixture.
These observations are untimed because the lifecycle outputs differ.

Four separate runs repeated the sibling-script benchmark above with the new
Rook build. Each engine or version matched 86 workflows per delay and run.
The two runs per comparison reverse engine and delay order. The new Rook
revokes obsolete snapshots when a load listener changes the document. When
the document stamp stays current, the worker can deliver iframe events and
complete the owning window in a single broker call.

| Script delay | Comparison | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook A/B | Rook previous | 26.2 to 26.9 | 29.1 to 38.9 | 36.4 to 36.7 | 68.8 to 69.0 | 37.6 to 38.7 |
| 0 ms | Rook A/B | Rook current | 26.7 to 27.2 | 29.2 to 30.7 | 36.7 to 37.1 | 70.0 | 36.9 to 38.1 |
| 25 ms | Rook A/B | Rook previous | 62.2 to 64.5 | 67.5 to 69.6 | 40.0 to 43.0 | 68.4 to 68.7 | 14.8 to 15.6 |
| 25 ms | Rook A/B | Rook current | 63.0 to 64.1 | 65.7 to 67.8 | 40.1 to 42.2 | 69.5 to 70.0 | 14.8 to 15.6 |
| 0 ms | Obscura pair | Rook current | 27.2 to 27.6 | 30.6 to 34.2 | 37.4 to 37.8 | 69.6 to 70.4 | 37.6 to 38.9 |
| 0 ms | Obscura pair | Obscura v0.2.9 | 10.4 to 11.0 | 12.1 to 29.9 | 9.4 to 10.0 | 29.0 to 30.9 | 103.1 to 104.4 |
| 25 ms | Obscura pair | Rook current | 71.9 to 76.3 | 81.1 to 84.3 | 51.9 to 56.2 | 69.6 to 70.7 | 14.9 to 15.2 |
| 25 ms | Obscura pair | Obscura v0.2.9 | 78.5 to 78.6 | 85.4 to 85.5 | 13.9 to 14.3 | 30.1 to 30.9 | 12.3 to 12.4 |

The Rook A/B runs show similar p50 and roughly 1 MiB more sampled RSS for the
current build. The current build retains lower latency on the delayed sibling
profile in both Obscura runs. Obscura remains faster on the zero-delay profile
and uses less CPU and RSS at both delays.

### Eager document fetch during a parser wait

Commit `9c201ef` ran an owned fixture with an eager iframe followed by a
parser-blocking external script. Two Rook version A/B runs and two Obscura
v0.2.9 runs reversed engine and delay order. All 86 workflows per engine or
version, delay and run matched the parent text, child heading and three
cookie-free HTTP requests. The controlled delay applies independently to the
parent script and the iframe document. CPU and RSS cover each full process tree.

| Delay | Comparison | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook A/B | Rook previous | 21.5 to 22.6 | 25.1 to 25.5 | 18.5 to 19.4 | 49.5 to 50.6 | 46.7 to 47.1 |
| 0 ms | Rook A/B | Rook current | 21.7 to 22.2 | 25.1 to 25.4 | 18.4 to 18.8 | 49.3 to 50.4 | 47.0 to 48.6 |
| 25 ms | Rook A/B | Rook previous | 77.2 to 77.3 | 82.1 to 83.7 | 27.0 to 27.4 | 49.4 to 50.1 | 12.8 to 13.0 |
| 25 ms | Rook A/B | Rook current | 62.1 to 64.3 | 69.0 to 70.3 | 27.0 to 27.5 | 49.2 to 49.3 | 16.4 to 16.7 |
| 0 ms | Obscura pair | Rook current | 22.2 to 22.7 | 35.8 to 43.5 | 19.1 to 19.2 | 49.8 to 50.0 | 48.2 to 49.1 |
| 0 ms | Obscura pair | Obscura v0.2.9 | 7.6 to 7.7 | 12.4 to 14.3 | 7.0 to 7.1 | 28.2 | 147.6 to 153.8 |
| 25 ms | Obscura pair | Rook current | 65.4 to 67.5 | 72.5 to 74.1 | 28.6 to 31.2 | 49.9 | 15.6 to 16.1 |
| 25 ms | Obscura pair | Obscura v0.2.9 | 42.4 to 43.1 | 46.1 to 46.4 | 9.9 | 27.8 | 22.7 to 22.9 |

Rook reduced delayed p50 by about 17 to 20 percent against the previous build.
Obscura had lower latency, CPU, and sampled RSS in both configurations. The
Rook A/B and Obscura pair were measured separately.

The untimed ordering gate makes each local response wait for the other request.
Rook, Chrome and Firefox completed the overlap. The previous Rook build
completed the same output after the parent script's wait expired. Further gates
covered actual overlap with a body stylesheet, reuse without a second GET,
slot limits, cookie isolation, and cancellation of a superseded redirect.

### Child script execution during a parser wait

Commit `954d0b1` ran a root page with a parser-blocking external script and
an iframe with its own external script. All 86 workflows per build or engine,
delay and run produced the same two DOM values and four cookie-free HTTP
requests. The 25 ms wait applies independently to the two script responses.
Each comparison had two runs with reversed engine and delay order.

| Delay | Comparison | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook A/B | Rook previous | 21.1 to 21.8 | 23.7 to 27.6 | 18.2 to 18.7 | 51.0 to 51.1 | 43.3 to 45.9 |
| 0 ms | Rook A/B | Rook current | 20.7 to 21.5 | 22.7 to 26.3 | 18.4 to 19.0 | 51.2 to 51.3 | 45.9 to 47.3 |
| 25 ms | Rook A/B | Rook previous | 98.6 to 101.6 | 106.9 to 107.7 | 28.9 to 31.0 | 51.1 to 51.7 | 9.7 to 9.8 |
| 25 ms | Rook A/B | Rook current | 64.7 to 65.7 | 71.9 to 77.1 | 27.9 to 28.1 | 51.3 | 16.3 to 16.4 |
| 0 ms | Obscura pair | Rook current | 21.7 to 22.0 | 25.5 to 26.2 | 19.1 to 19.4 | 51.3 to 51.4 | 44.7 to 45.3 |
| 0 ms | Obscura pair | Obscura v0.2.9 | 7.8 | 8.6 to 8.7 | 7.0 | 27.0 to 27.8 | 137.1 to 138.9 |
| 25 ms | Obscura pair | Rook current | 72.4 to 72.9 | 77.6 to 78.6 | 32.9 to 33.8 | 50.8 to 51.3 | 15.8 to 15.9 |
| 25 ms | Obscura pair | Obscura v0.2.9 | 75.0 to 76.8 | 82.1 to 84.1 | 12.3 to 12.6 | 27.1 to 27.3 | 12.7 to 12.8 |

Delayed p50 dropped about 34 to 35 percent in the version A/B. The new build
also had lower latency and higher throughput on the delayed fixture in both
separately measured Obscura runs. Obscura had lower latency at zero added
delay and used less CPU and sampled RSS at both delays.

The untimed ordering gate made the parent script server wait for an HTTP
signal sent by the child's JavaScript. Rook, Chrome and Firefox reached that
signal before the parent response. The previous Rook build reached it after
the parent server's wait expired. Further gates checked the child's original
viewport, its later resize, cookie isolation, a held request in a revoked
worker, sandboxed and denied children, and a real HTTPS document.

### Child script execution during a stylesheet wait

Commit `1c00978` ran an owned fixture with an eager iframe and a blocking
stylesheet. The stylesheet server waited for an HTTP request sent by the
child's script. Rook and Chrome 159 sent that request before the stylesheet
returned. Firefox 162 fetched the child document during the wait and executed the
script after the response. Both references and Rook reported the same final
computed color, child heading and child-before-window load sequence. The HTML
standard also defines a script-blocking stylesheet check on the container
document. Rook's early execution applies to the isolated child session.
[HTML Standard](https://html.spec.whatwg.org/multipage/semantics.html#interactions-of-styling-and-scripting)

Additional checks covered a stylesheet in the head holding an inline parser
script, the same iframe resizing from 180 to 260 CSS pixels, cookie isolation,
and a source change while CSS was outstanding. The old worker's held response
was released only after the replacement document was requested. The old worker
could no longer follow up on that response. A separate navigation loaded
`https://example.com/` inside the owned parent.

The stylesheet benchmark required the computed color, the child's updated
heading, and the same four cookie-free HTTP requests. Both Rook builds
completed all 86 workflows per delay and run. The controlled delay applies
independently to the stylesheet and the child script. The previous build,
`25b0662`, spent about two seconds in its initial worker wait after the
document was ready to hand iframe completion to the broker. The following
ranges cover both engine orders on macOS arm64.

| Delay | Rook build | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Previous | 2048.6 to 2050.5 | 2052.8 to 2053.8 | 51.9 to 52.8 | 51.7 to 52.0 | 0.49 |
| 0 ms | Current | 35.5 to 39.7 | 54.2 to 57.2 | 30.0 to 32.9 | 51.5 to 51.9 | 35.6 to 38.3 |
| 25 ms | Previous | 2083.6 to 2084.4 | 2088.3 to 2088.5 | 53.5 to 54.6 | 51.4 to 52.0 | 0.48 |
| 25 ms | Current | 71.9 to 73.1 | 77.1 to 77.5 | 33.6 to 35.4 | 51.5 to 51.6 | 16.0 to 16.4 |

Obscura v0.2.9 reported black for the parent color in the stylesheet profile.
Rook passed 57 of 57 correctness workflows at each delay and Obscura passed
zero. The stylesheet profile has no eligible Obscura timing comparison.

The same Rook build ran the parser-blocking script fixture against pinned
Obscura v0.2.9. Both engines completed all 86 workflows per delay and run
with matching parent and child DOM values and four owned HTTP requests.

| Delay | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 21.5 to 22.7 | 23.5 to 26.1 | 18.9 to 19.7 | 50.8 to 50.9 | 45.0 to 46.6 |
| 0 ms | Obscura v0.2.9 | 7.5 to 7.8 | 8.2 to 9.0 | 6.7 to 7.1 | 26.7 to 26.8 | 141.2 to 143.3 |
| 25 ms | Rook | 67.8 to 68.6 | 75.5 | 32.2 to 32.9 | 50.9 | 15.7 to 17.1 |
| 25 ms | Obscura v0.2.9 | 75.2 to 76.0 | 82.8 to 83.7 | 11.8 to 12.5 | 27.4 to 27.9 | 12.8 to 13.1 |

### Worker preparation during the iframe document request

Commit `bbe120a` overlapped the worker bootstrap with the eager child document
request. The owned fixture identified each worker by PID and creation time.
It observed the prepared worker while the server held the child HTML and saw
the same worker execute the child script and publish the session. It also
covered reuse after the parent parser resumed, reaping before a replacement
request, X-Frame-Options denial, cookie isolation, and teardown on session close.

The performance fixture delayed the child document and the two external
scripts independently. Both Rook builds and pinned Obscura v0.2.9 completed
86 correct workflows per engine, delay and run with the same two DOM results
and four cookie-free HTTP requests. The ranges cover two separate Rook A/B
and two Obscura runs on macOS arm64 in opposite engine and delay orders.
CPU and sampled RSS cover the full engine process tree.

| Delay | Comparison | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook A/B | Rook previous | 22.1 to 22.3 | 23.4 to 23.7 | 19.4 to 19.5 | 50.8 to 51.4 | 42.8 to 45.4 |
| 0 ms | Rook A/B | Rook current | 21.5 to 21.7 | 22.7 to 23.0 | 19.6 to 19.7 | 50.8 to 51.3 | 44.6 to 47.2 |
| 25 ms | Rook A/B | Rook previous | 99.6 to 101.4 | 107.5 to 108.0 | 33.1 to 33.5 | 50.9 to 51.3 | 9.8 |
| 25 ms | Rook A/B | Rook current | 75.8 to 77.5 | 82.8 to 83.7 | 28.5 to 28.8 | 51.3 | 12.8 to 13.2 |
| 0 ms | Obscura pair | Rook current | 22.5 to 22.8 | 25.0 to 26.0 | 20.4 to 20.7 | 50.8 to 51.0 | 46.8 to 46.9 |
| 0 ms | Obscura pair | Obscura v0.2.9 | 8.0 | 9.0 to 9.2 | 7.2 to 7.3 | 27.8 | 133.4 to 136.3 |
| 25 ms | Obscura pair | Rook current | 76.0 to 79.5 | 83.3 to 87.1 | 32.6 to 33.0 | 51.0 to 51.5 | 12.8 to 12.9 |
| 25 ms | Obscura pair | Obscura v0.2.9 | 75.3 to 77.5 | 83.0 to 84.0 | 12.7 to 13.0 | 27.8 to 28.1 | 12.8 |

The delayed Rook A/B ran about 24 percent faster at p50 and used about 14
percent less CPU. Obscura used less CPU and RSS at both delays and had lower
latency at zero added delay. The delayed profiles were close in latency and
throughput.

### Window message workflow

Commit `e7e22b1` checked an actual two-origin iframe exchange against Chrome
and Firefox. The child returned a reply using `event.source`. The fixture
verified trusted event identity, origin checks, a copied cyclic graph with
shared typed-array buffers, and a child timer waking a parent agent wait.
Rook-specific checks covered revoked frame bindings, blocked DOM access,
opaque sandbox origin, and the document message budget.

The performance fixture measured navigation, a structured ping, the visible
reply in the parent DOM, and Rook child-session retirement. The delay applies
independently to the two HTTP documents. Rook completed 86 correct workflows
per delay and run. CPU and sampled RSS cover the full engine process tree.

| Delay | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | 21.5 to 22.8 | 26.2 to 29.5 | 18.7 to 19.4 | 50.7 to 50.8 | 43.5 to 44.4 |
| 25 ms | 76.4 to 77.3 | 82.6 to 84.5 | 25.6 to 26.2 | 50.6 to 51.2 | 13.0 to 13.2 |

In the correctness run, pinned Obscura v0.2.9 fetched both documents and
timed out waiting for the parent reply marker in all 57 workflows per delay.
Rook produced the expected reply in all 57. The messaging profile has no
eligible Obscura timing comparison.

The existing worker preparation profile still matched both builds' outputs
and HTTP requests. At zero added delay, p50 was 22.0 to 23.8 ms on the
previous Rook build and 22.2 to 23.7 ms on this build. One zero-delay run had
a 39.5 ms current p95 and a 25.1 ms previous p95. With 25 ms per response, one
order favored each build at p50. The pinned Obscura comparison on that
profile completed 86 correct workflows per run and delay.

| Delay | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 22.1 | 23.5 to 24.6 | 19.9 to 20.1 | 50.5 to 51.2 | 44.5 to 46.0 |
| 0 ms | Obscura v0.2.9 | 7.9 | 8.5 to 8.9 | 7.1 | 26.8 to 28.9 | 131.0 to 136.7 |
| 25 ms | Rook | 76.2 to 77.0 | 84.6 to 85.3 | 31.5 to 31.8 | 50.7 to 50.8 | 13.0 to 13.3 |
| 25 ms | Obscura v0.2.9 | 75.8 to 77.2 | 83.5 to 84.0 | 11.7 to 12.1 | 28.1 to 28.9 | 12.6 to 12.8 |

### Idle delivery over MCP and NDJSON

Commit `a52ea3c` ran an owned two-origin test that released the sender only
after the session request returned. The parent and child exchanged messages
and made an HTTP acknowledgement before the client sent another command.
Both transports also delivered the acknowledgement with half a JSON line
waiting on stdin. An idle handler switched the iframe source, attached the
replacement, and stopped the old worker before its scheduled request.
Another case delivered a 24-message burst in order across broker batches.
Malformed framing with a live session still reaped the worker before exit.
Chrome and Firefox also completed the idle round trip.

The previous Rook build could deliver the same acknowledgement after a
subsequent command. It produced none in the 800 ms idle observation windows.
The warm message workflow remained eligible on both builds in both engine
orders, with 86 correct workflows per build and delay. It measures the
complete navigation and message exchange, including retirement of the child.

| Delay | Rook build | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Previous | 20.2 to 22.3 | 21.5 to 33.7 | 17.7 to 19.4 | 50.6 | 45.1 to 47.7 |
| 0 ms | Idle delivery | 20.2 to 22.4 | 23.8 to 28.3 | 17.7 to 19.4 | 50.8 | 46.5 to 46.9 |
| 25 ms | Previous | 76.7 to 78.5 | 82.5 to 83.5 | 28.2 to 28.4 | 50.7 to 51.8 | 12.9 to 13.0 |
| 25 ms | Idle delivery | 76.0 to 77.7 | 83.0 to 83.1 | 28.1 to 28.9 | 51.3 | 12.8 to 12.9 |

The matched Obscura v0.2.9 runs used the existing iframe worker preparation
workflow. Both engines completed 86 correct workflows per delay and order.
Rook's zero-delay p50 was 21.9 to 23.2 ms and Obscura's was 7.9 to 8.0 ms.
With 25 ms per response, those ranges were 77.3 to 77.4 and 74.9 to 75.9 ms.
Obscura used less process-tree CPU and sampled RSS in both delay cases.

### Nested window routing

Commit `2cf1de1` exercised three origins with a top window, two direct frames,
and a grandchild. Both browser references completed the nested round trip and
an indexed send. The native checks also verified that a retained
`event.source` endpoint loses access when the sending document navigates.
Chrome and Firefox produced the same indices after removal and put a moved
iframe last in the tested enumeration.

The nested messaging benchmark included navigation, a grandchild posting to
`top`, the root replying to `event.source`, and the expected visible reply
in the root. It required three cookie-free GETs and included Rook's child
session retirement. Both engines passed all 86 workflows per delay and
order. CPU and sampled RSS cover the full engine process tree.

| Delay | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 37.9 to 39.9 | 39.6 to 43.3 | 34.7 to 36.6 | 73.1 to 73.8 | 25.1 to 26.1 |
| 0 ms | Obscura v0.2.9 | 9.7 to 10.4 | 10.1 to 11.7 | 9.1 to 9.8 | 28.9 to 29.9 | 106.8 to 106.9 |
| 25 ms | Rook | 112.4 to 114.7 | 123.3 to 125.4 | 53.6 to 55.0 | 73.8 to 73.9 | 8.7 to 9.0 |
| 25 ms | Obscura v0.2.9 | 108.9 to 110.5 | 119.9 to 121.6 | 15.5 to 16.2 | 30.1 to 30.4 | 8.5 to 8.6 |

The existing nested click-and-read workflow also passed all 86 workflows
per delay and order in a Rook version A/B. Zero-delay p50 was 37.0 to 39.1 ms
in this build and 36.9 to 39.3 ms in its predecessor. With 25 ms per delayed
document, p50 was 110.6 to 111.3 ms and 111.0 to 111.9 ms, respectively.

#### Native binding checks

Commit `b7a70b3` made the attachment check read-only and shared the result
for common ancestry within one delivery. The worker test covers changed
source and sandbox attributes, a detached element, a foreign owner URL and
preservation of a pending navigation. The reference runs included the nested
reply, indexed sends, idle delivery and iframe layout in Chrome and Firefox.

The matched A/B repeated the nested window round trip. The new build recorded
37.6 to 38.6 ms p50 at zero delay and 111.1 to 113.9 ms at 25 ms per response.
The previous build recorded 36.6 to 38.5 ms and 112.1 to 112.7 ms. p95 stayed
within 1 ms of the previous build in every matched run. These measurements
showed no consistent end-to-end speedup.

Both comparison engines completed all 86 workflows per delay and order,
with the expected reply and three GETs. The ranges cover the two
opposite-order runs against pinned Obscura v0.2.9.

| Delay | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 39.1 to 40.1 | 41.4 to 44.2 | 35.7 to 36.4 | 72.9 to 73.3 | 25.8 to 26.6 |
| 0 ms | Obscura v0.2.9 | 10.1 to 10.3 | 11.0 | 9.5 to 9.7 | 28.8 to 29.1 | 108.8 to 112.5 |
| 25 ms | Rook | 114.4 to 117.2 | 123.9 to 127.0 | 55.1 to 57.0 | 73.8 to 74.1 | 8.9 |
| 25 ms | Obscura v0.2.9 | 111.7 to 112.8 | 119.7 to 122.1 | 15.6 to 16.7 | 30.1 to 30.2 | 8.3 to 8.8 |

#### Nested parser overlap

Commit `d702d53` ran the grandchild script while the middle frame was waiting
on a stylesheet. Chrome also executed during that wait. Firefox completed
the same DOM output after release. Separate fixtures delivered a valid
grandchild response after its outer ancestor detached, during either a
stylesheet or a classic script wait. They observed neither the grandchild's
script GET nor its execution marker. The cross-origin fixture denied a
grandchild whose CSP permitted the immediate parent but excluded the top
document.

The paired benchmark verified text produced by both external scripts and
five cookie-free HTTP GETs. The middle blocking script had a fixed 75 ms
response delay, plus the profile delay added independently to every
response. Each build completed all 86 workflows per delay and order.

| Additional delay | Rook build | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Previous | 142.6 to 144.1 | 149.3 to 150.3 | 54.8 to 55.2 | 73.1 to 73.6 | 7.0 to 7.1 |
| 0 ms | Nested overlap | 114.3 to 115.3 | 120.5 to 128.5 | 48.0 to 49.0 | 73.2 to 73.6 | 8.6 |
| 25 ms | Previous | 262.8 to 264.3 | 273.8 to 274.9 | 62.1 to 62.3 | 73.6 | 3.8 |
| 25 ms | Nested overlap | 195.6 to 196.1 | 203.8 to 204.1 | 55.1 to 59.6 | 73.0 to 73.4 | 5.1 |

Four untimed Obscura v0.2.9 probes fetched all five resources and left the
grandchild's heading at its initial value after the bounded wait. The
matched Obscura comparison used the separate nested window round-trip
fixture. Both engines completed all 86 workflows per delay and order. At
zero added delay, Rook's p50 was 36.8 to 39.8 ms with 73.5 to 74.1 MiB
sampled whole-tree RSS. Obscura's p50 was 9.6 to 10.3 ms with about 30 MiB
RSS. With 25 ms per response, p50 was 112.4 to 114.2 ms for Rook and 109.4
to 109.5 ms for Obscura.

### Staggered sibling responses

Commit `a2bf6fc` exercised a parent with two eager siblings. The fixture
held the first frame's HTML response until the second frame's script made a
fetch. Rook, Chrome and Firefox made that fetch after the first frame's GET
and before its response. The previous Rook build reached both expected DOM
results after the response was released by the test deadline. The updated
broker published both child sessions in document order.

Both Rook and pinned Obscura v0.2.9 completed all 86 workflows per delay and
order with the two expected DOM values and five cookie-free GETs. The
benchmark added a fixed 75 ms to the first iframe's document response and
to the second iframe's blocking script response. The additional profile
delay applied independently to both scripts. The ranges below cover two
opposite-order runs on macOS arm64.

| Additional delay | Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 0 ms | Rook | 124.5 to 124.9 | 132.2 to 136.1 | 59.7 to 60.6 | 71.1 to 71.7 | 8.1 to 8.3 |
| 0 ms | Obscura v0.2.9 | 151.8 to 153.7 | 159.1 to 163.3 | 17.1 to 18.2 | 30.9 | 6.3 to 6.5 |
| 25 ms | Rook | 151.2 to 152.8 | 161.8 to 164.2 | 61.3 to 61.6 | 71.1 to 71.4 | 6.8 |
| 25 ms | Obscura v0.2.9 | 214.2 to 216.3 | 223.3 to 226.1 | 21.9 to 22.5 | 30.0 to 30.9 | 4.6 |

Three attempts to compare Rook versions lost eligibility for one
engine/delay pair apiece after a 15-second session-close timeout. Two
timeouts occurred on the previous build at 0 ms and one on the updated
build at 25 ms. The other engine/delay pairs finished. In the nested
click-and-read control both versions completed all workflows, with a 0 ms
p50 of 38.7 ms for the updated build and 38.8 ms for the previous build.
Each build completed 125 additional serial workflows. A monitored rerun
also completed all 86 workflows per engine at each delay. The cause of the
intermittent close timeout was later captured as an output pipe inherited by
a sibling worker. [Worker descriptor isolation](PROCESS-RESOURCES.md#worker-descriptor-isolation)

The rebuilt launcher in `d127e3a` completed all 86 staggered workflows per
delay and order against pinned Obscura v0.2.9. The 0 ms p50 was 124.0 to
127.1 ms for Rook and 152.2 to 154.7 ms for Obscura. At 25 ms additional
delay per script it was 150.0 to 155.8 ms and 212.2 to 216.2 ms,
respectively. Rook's measured whole-tree RSS was 70.7 to 71.7 MiB, compared
with 29.4 to 30.9 MiB for Obscura. The previous Rook build again hit the
15-second session-close timeout in the 0 ms A/B run. At 25 ms both Rook
versions completed all workflows with a p50 of 148.1 and 149.7 ms.

### Responsive iframe viewport

Commit `a16aadc` alternated a warm parent viewport between 320 and 480 CSS
pixels wide. The attached child alternated between 160 and 240 CSS pixels
and crossed its 200-pixel media breakpoint. Each measured workflow verified
the child's viewport, control position, resize event and media change event.
Rook, Chrome and Firefox each completed all 85 measured workflows.

| Engine | p50 (ms) | p95 (ms) | CPU (ms) | RSS (MiB) | Workflows/s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rook | 1.54 | 2.86 | 1.37 | 46.38 | 1242.56 |
| Chrome | 3.93 | 12.14 | 3.91 | 1122.38 | 66.33 |
| Firefox | 11.68 | 49.33 | 25.77 | 1887.94 | 74.82 |

Rook synchronizes the child during the controller operation. The Chrome and
Firefox measurements include their resize and media event scheduling. The
untimed Obscura v0.2.9 probe changed the same iframe element's width from 160
to 240 CSS pixels. Its child reported 100 by 20 CSS pixels in both cases and
produced neither event, so the responsive profile has no Obscura timing row.
