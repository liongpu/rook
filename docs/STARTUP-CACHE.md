# Trusted bootstrap code cache: checkpoint 0.34

The build compiles the original DOM, navigator and Fetch bootstrap files once
with the exact same pinned V8 package/flags. It does not run them. The resulting
code-cache bytes are embedded in the worker executable. There is no runtime cache
file, website cache input or new public AI/page control for this mechanism.

Each document still constructs a fresh V8 isolate/context, native DOM and host
slots, then runs the bootstrap code against its new callbacks. The cached data
contains compiled code, not a serialized realm, DOM, callback, page data or user
secret. Navigation/session/default action/origin/SSRF/CSP/resource policies remain
in the existing native paths. User page scripts/modules compile through their
normal separate paths.

Each original cache is bounded to 1 MiB at build. Host/target must match to produce
cache bytes; otherwise the build emits empty caches for source fallback. At run
time the V8 version/flags tag must match. Mismatches/empty data use source compile;
V8 also falls back to supplied source if it rejects a compatible-tag cache.
These bytes must remain trusted executable contents: this implementation does
not accept cached bytecode from disk, plugins or web input. Cross-platform builds,
malicious cache deserialization/fuzz resistance and production hard isolation are
not established by this checkpoint.

The retained unit gates require actual acceptance of each embedded cache by the
current V8, source fallback on a deliberately incompatible tag, and fresh global/
prototype/native wrapper state. The actual MCP gate matches the generated blobs
inside the real worker executable and verifies separate/reloaded DOM/prototype/
Fetch-host worlds. Full native integration/oracle/HTTPS checks remain separate.

There is a binary/code memory and build-host V8 tradeoff. The version A/B test
compares equal outputs against the previous validated source-compilation build;
current Obscura cold/warm CPU, sampled full-tree RSS and throughput are measured
separately. Creating a realm in a warm worker is distinct from cold process
startup or loading/rendering an arbitrary website. Exact bytes, pins, counts and
results are in reports/latest/bootstrap-cache.json, reuse-ab.json and
validation.json. Cache offsets/hashes in the retained worker allow rechecking
the embedded bytes after generated build files are removed. No overall browser or security win follows from bootstrap speed.
The complete browser goal stays active.

Checkpoint 0.50 keeps these three compile-only caches for source initialization
and builds them against the same startup image used by all runtime isolates.
The separate JS-only DOM/Fetch image and one-time fresh-host hydration have
additional gates; see [BOOTSTRAP-SNAPSHOT.md](BOOTSTRAP-SNAPSHOT.md). Old cache
validation alone does not prove image restoration or state isolation.
