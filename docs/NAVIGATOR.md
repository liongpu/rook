# Navigator and runtime reuse checkpoint 0.8

Navigator is installed only in page realms, alongside the existing Rust DOM and
Fetch wrappers. Plain `rook js` remains a JavaScript execution profile. It does
not gain browser globals or host authority from this feature.

## Identity and capabilities

The Rust protocol owns one compile-time `USER_AGENT`, currently
`Rook/0.19.0 (Rust browser foundation)`, used both by the HTTP broker and the
page's initial Navigator. HTTP Accept-Language and navigator.language are en-US;
languages is a stable frozen array. Platform reports Rust's OS identifier.
The temporary bootstrap config function is deleted before page code runs.
Changing public JS properties cannot change native HTTP identity or policy.

The legacy ID fields follow the
[HTML NavigatorID Gecko compatibility mode](https://html.spec.whatwg.org/multipage/system-state.html#the-navigator-object).
Historical appCodeName/appName/product constants are Mozilla/Netscape/Gecko;
they do not identify Rook's engine. Vendor/vendorSub/oscpu are empty, productSub
is 20100101, taintEnabled returns false. appVersion is empty for Rook's UA format.
The actual runtime remains V8, with an original Rust browser core.

Cookie and PDF support are false; branded PluginArray and MimeTypeArray objects
are empty. javaEnabled returns false. Clipboard, service worker, permissions,
geolocation, mediaDevices and sendBeacon remain absent. These facilities are
not emulated with successful no-ops. onLine is true in the current online-only
profile, meaning connectivity might exist, not a network probe or guarantee.

hardwareConcurrency is available_parallelism reduced to at most two, falling
back to one. This is a fingerprinting reduction permitted by
[NavigatorConcurrentHardware](https://html.spec.whatwg.org/multipage/workers.html#navigatorconcurrenthardware),
not an OS CPU quota or a promise of Web Worker support. webdriver is true because
current page modes are automated, consistent with the
[WebDriver automation indicator](https://w3c.github.io/webdriver/#interface).
It does not claim implementation of the WebDriver wire protocol.

Navigator getters and collection methods check private WeakSet brands using
captured intrinsics. Constructors reject page construction. Read-only prototype
getters, frozen languages, collection argument conversion and illegal receivers
have owned tests. The global navigator is read-only by assignment;
clientInformation is a replaceable alias, following
[Window IDL](https://html.spec.whatwg.org/multipage/nav-history-apis.html#the-window-object).
Public configurable properties remain mutable by page code; identity reporting
is not an authorization mechanism. WindowProxy, frames, complete WebIDL and
browser-wide device/locale preferences remain outside this subset.

## Deadline reuse and lazy DNS

Each persistent worker starts one sleeping watchdog on its first successful
realm initialization. Each operation arms it with a monotonic deadline and that
operation's V8 isolate handle. The watchdog holds its mutex through termination.
Finishing or dropping the guard takes the same lock and clears the handle before
another operation can arm. Deadline completion also checks elapsed time if
scheduling delayed the watchdog. The worker keeps no isolate handle in the idle
watchdog and joins the thread when its runtime drops. Each document still has a
fresh Engine, isolate and DOM. Standalone Engines own their own watchdog.

The existing 250 ms active-operation/load budget, realm poisoning, parent
3-second worker deadline and native quotas remain. Network idle time is still
outside cumulative active load work. Rust/OS native calls are not preempted by
V8 termination; the parent's hard worker deadline is a separate boundary.

Broker clones share a lazy OnceLock DNS pool. Literal IP requests start no DNS
threads. The first hostname resolution creates the existing two-thread/four-job
pool, retaining bounded answers, timeout and all IP/port/origin/peer checks.
Localhost resolution does not acquire a loopback capability.

## Reproduction

```sh
python3 scripts/check_identity.py artifacts/rook
python3 scripts/check_fragments.py artifacts/rook --chrome --corpus benchmarks/navigator.json --skip-extra --output reports/latest/navigator-correctness.json
# Requires explicitly preserved validated old executable pair before promotion:
target/benchmark-env/bin/python scripts/benchmark_reuse_ab.py --old artifacts/rook --new target/release/rook --runs 30
```

The version A/B compares five equal cold workloads and serial warm public AI
round trips. Warm batches exclude realm loading and one warmup, include Python
IPC/output validation overhead and check every mutation/read output. They do not
measure concurrent throughput, warm CPU/RSS or Obscura warm performance. Full
production quotas/audit/compatibility and the original goal remain open.
