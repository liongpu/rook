# Fetch API checkpoint 0.16

This bounded HTTP(S) implementation follows the implemented paths in the
[Fetch Standard](https://fetch.spec.whatwg.org/). It is not complete Fetch/WebIDL,
WPT conformance, a security audit or whole-web compatibility.

## Request, bodies and headers

`fetch(url, init)` and `fetch(request, init)` return promises. `Request` supports
relative URL resolution, URL fragments, method normalization, request headers,
mode/redirect/credentials, dependent abort signals, clone and body consumption.
GET/HEAD reject non-null bodies; CONNECT/TRACE/TRACK are forbidden. Standard method
spellings are normalized, custom method case is preserved. HTTP errors resolve;
network/CORS/policy errors reject TypeError. The broker derives source origin from
its native document scope, never page getters or serialized Origin headers.

Body sources are strings, ArrayBuffer/views/DataView, URLSearchParams and scalar
FormData. Construction snapshots bytes/entries, generates appropriate Content-Type
unless supplied, and uses OS-random multipart boundaries with collision checks.
Request and Response offer text/json/arrayBuffer/bytes, bodyUsed and independent
clones. Consuming a non-null body is once-only; null bodies stay unused. Text
uses UTF-8 replacement and BOM handling. The non-null `body` stream getter reports
unsupported rather than silently emulating a stream. No Blob/File/ReadableStream
or response.formData support yet. Synthetic Response uses the same bounded body
extraction and filters Set-Cookie/Set-Cookie2 through its response-header guard.

Headers has constructor/get/has/set/append/delete/iteration/forEach. Request guards
filter forbidden authority headers; no-cors guards filter non-safelisted fields.
Network response headers are immutable; synthetic response headers are mutable.
Rust independently validates normalized names, Latin1 ByteString values, counts,
size, forbidden methods/headers and no-cors safelists before accepting a job.
Latin1 request values are sent as actual bytes. User-Agent is additionally reserved
to Rook's fixed identity as a conservative product policy. Full WebIDL and response
header encoding remain incomplete. URLSearchParams implements repeated entries,
form-urlencoding, mutation, UTF-16-key sorting and live iteration with bounded pairs.

## Network, CORS and cancellation

All methods use the same Rust transport as navigation/scripts: TLS verification,
DNS/all-address/private-IP/port checks, approved-peer pinning, redirect bounds,
no proxy and response/decompression limits. Same-origin mode rejects crossings
before contact; HTTPS mixed content is blocked. Modes cors, same-origin, no-cors
and redirects follow/error/manual are implemented; no-cors requires follow.

Unsafe cross-origin methods/headers cause OPTIONS through that transport before
body send. Native checks require 2xx, valid ACAO, allowed method/header tokens,
and explicit Authorization permission rather than an ACAH wildcard. Safelisted
POST does not require ACAM just because an unsafe header caused preflight.
Permission cache belongs to one document, keyed by source origin, destination URL
without fragment, credentials-include flag, method and sorted unsafe header names. It holds at most 32 keys,
uses a 5-second default and caps max-age at 7,200 seconds. Invalid/duplicate ages
cache nothing; errors clear permissions conservatively. Fresh documents/sessions
get fresh caches. Cache hits still recheck DNS and peer policy for actual sends.
This is a conservative document-local cache, not a complete partitioned browser
network cache. Browsers may evict preflight permissions early.

301/302 POST and 303 non-GET/HEAD become GET and drop body/body headers; 307/308
preserve them. Origin is native and taints to null across redirects; Authorization
is removed on origin change. Every redirect and final CORS response is checked,
including duplicate ACAO rejection. Only safelisted/explicitly exposed response
headers cross IPC. Opaque/opaqueredirect responses expose no body/status/URL/headers.
Set-Cookie never enters the realm. CORP same-site is conservative; full ORB/COEP
and frame/opaque-origin models remain open.

AbortController/Signal supports reasons/events/throwIfAborted and dependent Request
signals. Cancellation is checked before hops, after preflight/DNS and before send.
The owned slow-OPTIONS barrier test proves abort prevents the subsequent body
request. Queued canceled work is skipped; late results are discarded. An already
running blocking transport can finish to its deadline; socket cancellation is not
instantaneous. Navigation/close replaces scope and invalidates late deliveries.

Fetch runs during idle/wait and does not delay document/window load. AI evaluate
does not await returned promises automatically; set a DOM predicate and wait:

```javascript
fetch('/api', {method: 'POST', headers: {'Content-Type': 'application/json'},
  body: JSON.stringify({name: 'Rook'})})
  .then(response => response.json())
  .then(data => {
    document.getElementById('out').textContent = data.message;
    document.body.setAttribute('data-ready', '1');
  });
```

Run `python3 examples/fetch.py artifacts/rook` for a real owned HTTP POST controlled
through native MCP. No new socket/file/process authority is granted to the worker.

## Bounds

| Bound | Value |
| --- | --- |
| Requests | 16/document, separate from 16 classic script resources |
| Request body / decoded response body | 64 KiB each |
| Prepared upload credits | 256 KiB/document, no refund on failure/abort |
| Attempted upload body bytes including redirect replays | 256 KiB/document, atomic native reservations |
| Delivered non-opaque response bytes | 256 KiB/document, broker and worker |
| Request headers | 128 names, 16 KiB Latin1 name/value bytes |
| Response exposed headers | 16 KiB, separate HTTP parser count cap |
| URL / serialized request wire | 4,096 bytes / 384 KiB |
| URLSearchParams / scalar FormData | 1,024 pairs, existing entry/serialization bounds |
| Deadline | 10 seconds including queue, transport/redirect sublimits |
| Async service | Shared two network threads, queue 64 for scripts + fetch |

IPC keeps command/generation IDs, bounded frames/queues and native replay/cancel
credits. Soft V8/DOM and these limits are not hard process/native/ArrayBuffer/
RSS/CPU quotas. CSP header/meta conservatively blocks page Fetch rather than
implementing full connect-src. Production isolation remains a separate gate.

## Evidence and differences

Owned Request/body/Headers/URLSearchParams corpus: 32 Rook and 32 Chrome outputs.
Transport: 43 Rook and 39 Chrome checks, with 38 shared contracts, one declared
reference difference and four Rook-only budget/policy/isolation checks. Chrome
159.0.8154.59 was observed allowing Authorization under ACAH `*` in the owned case;
Rook requires explicit permission per the standard. Actual wire captures preserve
both observations. This bounded reference difference is not an audit/CVE claim.
The older 42-case Fetch integration suite is retained.

The new Obscura v0.2.9 warm POST profile sends the same JSON twice. Rook captures
OPTIONS,POST,POST and bodyUsed=true; the observed Obscura capture adds a second
OPTIONS and omits bodyUsed. This strict equal-work/output profile is diagnostic,
not an eligible speed win. Extra OPTIONS alone does not prove nonconformance.
Reports retain captures, exact versions and input SHA-256 maps.

## Cookie extension 0.38

Credentials include now uses the session-private Rust cookie jar and exact
credentialed CORS permissions. Preflight never carries cookies. Set-Cookie stays
in the broker; document.cookie uses a private checked RPC and excludes HttpOnly.
See [COOKIES.md](COOKIES.md) for authority, bounds, evidence and differences.

## Still required

Full WebIDL/UTF-16/headers/streams and streaming backpressure, Blob/File, credentials
durability/privacy lifecycle, cache/referrer/integrity/keepalive/duplex policies, full origins/
frames/CORP/COEP/ORB/CSP, XHR/full modules/service workers and V8 foreground-task jobs.
Unsupported known options reject explicitly. Broader WPT/fuzz/audit and signed
release/update gates remain. Full goal stays active.
