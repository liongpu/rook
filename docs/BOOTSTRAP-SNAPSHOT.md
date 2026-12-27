# Fresh browser worlds from a build-only JS image

Checkpoint 0.50 reduces repeated bootstrap work. Every document still creates a
new V8 isolate with a 32 MiB JavaScript heap limit and a new Rust host, DOM,
module map, jobs and transport state. It restores original browser JS wrappers
from an immutable build image before binding current native callbacks. It never
captures an untrusted page or reuses an earlier page's isolate.

The image has a bare default context for JS-only execution/source initialization
and one explicit DOM/Fetch context. It contains original JS classes/functions,
empty wrapper brands/maps, the fixed empty Document wrapper at id0, and static
CSS IDL names from the same pure Rust helper used by normal initialization.
Navigator identity is read anew from Rust after restore. Rust DOM nodes, URLs,
cookie/storage values, network grants, embedder callback functions and host
pointers do not enter the image.

Image generation has no embedder callbacks. Before hydration, JS
forwarders allow only the fixed Document type and static CSS names. Other
operations throw. The build requires both private controller functions and
requires temporary bridge globals to have been deleted. Initialization failure
is reported after consuming/disposal of the snapshot creator. Original source
expressions are parenthesized to avoid automatic semicolon insertion after a
leading comment.

Rust consumes the binder from private V8 context data once and supplies six
new callback functions. They resolve current isolate slots for script insertion,
microtasks, DOM, storage, cookies and Fetch. Fixed argument lists and a private
null-prototype callback record avoid page-overridable array iterators. The
binder rejects repeated/invalid binding. No public global retains it. Restoring
a context creates a new global proxy; private hydration reattaches Window
aliases, weak branding and bound event methods before any page code runs.

All isolates in one process select the same startup image, including bare
JS-only and source-initialized worlds. This matters: an early mixed-image
prototype aborted in V8's shared read-only heap deserializer. The fix preserves
a bare default context inside the same image and builds fallback code caches
against that image. It does not hide the crash by serializing tests. A native
gate keeps snapshot, source and bare worlds simultaneously alive and checks
their distinct host callbacks.

Selection checks same-host generation, current V8 version/flags tag, image
size (256 bytes to 4 MiB), validity and rehash support. Incompatibility at initial
selection uses consistent source initialization; code caches also require image
compatibility. A later global flags change fails before creating another
isolate. The image is immutable compiled-in data, not a general loader for
external snapshots. The three fallback caches retain separate size, source,
tag, acceptance and source-fallback checks.

Native gates cover image compatibility, no authority before hydration,
one-time context data, concurrently live world modes and current
eval/Function/Wasm policy. The MCP HTTP fixture covers Window/global identity,
private bridges, no forged origin grants, fresh navigator/URL/timers,
prototype/global state, session isolation, broker storage persistence,
iterator poisoning, insertion, microtasks, Fetch and modules. Cookies remain
host-scoped across ports while localStorage follows exact origins. Positive
origin tests navigate real owned HTTP documents; a trusted HTML URL alone
still grants neither cookies nor storage. Twenty-four random/live-time samples
are functional smoke, not entropy-quality evidence. The full existing scoped
Chrome/reference corpora are run separately.

This trades an additional immutable image for less repeated JS setup. Binary
size, fresh-realm latency, whole-process-tree CPU/RSS and end-to-end throughput
must be measured. Intrusive stack sampling and pre-freeze A/B diagnostics are
not the final performance evidence. See [validation](VALIDATION.md) for the
frozen final pair and all measured results, including unfavorable ones.

V8 describes the general technique in its
[custom startup snapshots overview](https://v8.dev/blog/custom-startup-snapshots).
This implementation uses the pinned Rusty V8 158.1.0 APIs and checks their actual
behavior; the older overview is not a current API/security guarantee.
Full browser compatibility, frames/origin contexts, hard native CPU/RSS,
sustained fuzz/sanitizers, an independent audit and signed release/update gates
remain open.
