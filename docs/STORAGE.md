# Native Web Storage: checkpoint 0.37

Rook now exposes localStorage and sessionStorage, backed by a Rust vault in the
trusted broker and a bounded UTF-16 mirror in the current document's worker.
Each AI session is an isolated ephemeral browser context with one document.
Both areas survive same-origin navigation within that context and expire when
it closes. This is not a durable disk profile or shared multi-window context.

Only a successful broker HTTP(S) document fetch grants access. The trusted final
response URL, after redirects, determines canonical scheme/host/port; paths,
queries, fragments and default port spelling do not create new areas. An HTML
`load` URL is metadata and grants no storage, including when it looks like a
website that already has stored data. Opaque/about:blank/file documents fail with
SecurityError. Changing base/location/page prototypes cannot select a vault.
A broker-only provenance field is skipped by serialization and rejected in
client Request JSON; it is never accepted from a page or a public load command.

The broker sends only the current origin's two areas with the Load command.
Native Storage writes send ordered generation/sequence-checked deltas; events
contain no origin selector. Reads remain synchronous and native in the worker.
Reset drains preceding writes through its FIFO reply, then revokes the old grant
in the broker reader before accepting another document. This preserves writes
from idle timers and immediately before navigation. Failed realm replies also
revoke the grant. Replayed/future/unknown/no-grant or post-reset storage events
kill the worker rather than accepting an unsolicited update. Three sandbox
probes exercise no-grant, duplicate sequence and post-reset messages through
actual child-process IPC; they do not replace an independent security review.

A new document receives a fresh V8 isolate and fresh private wrappers. Broker
persistence is separate from JavaScript globals and prototype changes. This is
not OS process-per-origin isolation: the session still reuses a sandbox worker
process across documents. V8 memory-corruption/site-isolation and hard native
resource protections remain production gates.

Storage has same-object getters, length/key/getItem/setItem/removeItem/clear,
named property reads/writes/deletion, enumeration, descriptor and symbol-expando
behavior. Native keys and values are UTF-16 code-unit vectors, preserving NUL,
astral pairs and unpaired surrogates across broker serialization/navigation.
Page conversion runs before any Rust RefCell borrow. Atomic quota failures throw
recoverable QuotaExceededError and retain the previous committed value. No-op
writes and missing deletes emit no delta or self storage event.

StorageEvent supports construction, typed nullable values, USVString URL,
Storage receiver branding and legacy initStorageEvent. Initializer getters run
once in dictionary order; reinitialization during dispatch has no effect.
There are no simultaneously active same-context peers in this architecture, so
cross-window/frame storage broadcasts are not implemented. Independent AI
sessions deliberately do not share a local area.

The bounded profile is explicit:

| Scope | Bound |
| --- | --- |
| Each local or session area | 8,192 UTF-16 units across keys and values, 512 entries |
| AI session/context | 32 nonempty origins, 131,072 total UTF-16 units |
| Document lifetime | 4,096 actual changes, 524,288 key/value mutation units |
| Native input conversion | 65,536 UTF-16 units per argument |
| Transport | Existing 512 KiB frame bounds also apply to seeded Load frames |

Area size is 16 KiB when counted as UTF-16 bytes, below ordinary desktop browser
quotas. Small old entries can be replaced/removed to recover space. New documents
restore the same bounded data and renew document event/payload credits; closing
a session deletes both types. The vault calculates remaining context capacity
before granting a document, so a write is not first accepted locally and later
refused because another origin already consumed the session allowance. These
are accounting bounds, not hard RSS/CPU/allocator caps or disk durability.

35 owned actual HTTP cases compare Storage/StorageEvent with disposable Chrome159
using fresh documents and cleared areas;33 share expectations. Two native
interceptor differences remain explicit: Chrome enumerates some inherited names
while hiding their descriptors, and accepts nonconfigurable named definitions
while ignoring descriptor flags. The JavaScript Proxy facade uses descriptor
visibility consistently and refuses explicitly nonconfigurable definitions.
These are not counted as shared parity or remapped into successful comparisons.
The governing [Web Storage algorithms](https://html.spec.whatwg.org/multipage/webstorage.html)
allow implementation-defined key order, so comparisons sort enumerated keys.

The actual MCP authority suite additionally checks session/port/redirect/base URL
partitioning, opaque metadata and forged provenance, page overrides, native
brands, idle/pre-navigation FIFO persistence, independent quotas, atomic failure
and fresh-document recovery. The public HTTPS smoke writes both areas on Example
Domain and reads them after a real same-origin navigation. None of these checks
establishes arbitrary-site or production compatibility.

`python3 examples/storage.py artifacts/rook` runs an owned HTTP checkout. AI fills
a name and clicks Continue. The page stores a name/cart and navigates; checkout
reads the two native areas in a fresh realm. AI confirms a real POST, the fixture
checks `person=Rook&cart=book-2`, and the receipt clears the areas. This functional
example is not a new comparative Obscura performance profile. Existing cold,
two independent warm, A/B and PNG measurements are rerun for the full new pair.

Still open: durable/encrypted profiles and data-management UI, multiple windows/
frames in a shared context and storage event delivery/cloning/lifecycle rules,
IndexedDB, durable cookie profiles, full origins/agent clusters/site isolation, complete legacy
platform/WebIDL, sustained fuzzing, independent audit and signed platform release.
The full browser goal stays active.

Checkpoint 0.38 also uses the private broker document provenance for
[HTTP cookies](COOKIES.md). Cookie state stays in the broker; it is not part of
the Storage mirror or public load metadata.
