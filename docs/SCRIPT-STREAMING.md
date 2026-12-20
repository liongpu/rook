# Bounded large JavaScript source transport

Checkpoint 0.49 lets original Rust networking and source preparation deliver
larger classic/ES/JSON scripts to V8. The HTML parser, DOM, network policy and AI
API remain original Rust. V8 remains the JavaScript engine. This is headless
prototype compatibility work; full browser and production security gates remain
open.

| Resource | Bound |
| --- | --- |
| HTTP script representation after content decoding | 2 MiB/file |
| Script source after character decoding | 2 MiB/file |
| Broker accepted external source/document | 8 MiB lifetime, no refunds |
| Runtime executed inline/external/dynamic source/document | 8 MiB lifetime |
| External script grants | 16/document, shared classic/modules |
| Total executed scripts | 64/document |
| AI evaluate source | 64 KiB |
| NDJSON frame | 512 KiB |
| Source fragment | 32 KiB UTF-8 bytes, scalar boundary |
| Bulk frames queued or being written | 8 leased credits/session |
| CSS source | 64 KiB/file, 256 KiB/document, unchanged |

The sender serializes one fragment at a time. A typed start header carries
generation, token, expected source bytes and broker metadata; ordered chunks
carry exact byte offsets; end validates the completed byte count. Blocking
resume and unsolicited delivery retain their command IDs and routing. Small
replies retain the previous wire shape and share lifetime accounting.

The worker's stdin thread assembles text before the main V8 command queue.
Cookie replies have a separate worker lane. Eight bulk leases leave room in the
broker writer queue for controls. The writer signals waiting producers when it
takes a frame, releases a bulk lease, or closes the receiver. A lease lasts
until the frame is written or discarded. Resource producers also check permit
revocation on a short interval during a stalled send. The original absolute
deadline applies to each send. Document loads and blocking script replies move
owned buffers through the guarded send path, including when they span frames.

Headers validate token class, per-file and cumulative bytes before allocating.
Duplicate tokens, gaps, repeats, wrong command IDs, truncation and future
generations fail the protocol. Navigation/reset discard partial sources and
accounting; old-generation fragments are discarded. Failed or cancelled
transfers never execute a partial source. Existing worker/process deadlines
bound stalled operations. These logical bounds do not prove hard native
allocation, process RSS or CPU limits.

Character decoding, MIME, TLS, redirect, origin, CORS/CORP, CSP, SSRF and
representation-byte SRI checks still occur in the broker. Page getters and AI
evaluate cannot construct resource grants. HTTP bodies and decoded strings have
separate per-file checks. An external resource over quota fails without running
its source; runtime or invalid AI request failures can retire the realm, with
fresh navigation required to recover.

The correctness fixture includes an unmodified 545945-byte Lodash 4.18.1 source
and MIT notice, pinned to commit
[cb0b9b9212521c08e3eafe7c8cb0af1b42b6649e](https://github.com/lodash/lodash/tree/cb0b9b9212521c08e3eafe7c8cb0af1b42b6649e).
The offline verifier checks bytes, SHA-256, Git blob IDs and version. The bundle
is served only by the owned test HTTP fixture and executed inside browser
workers, never as a host setup script or shipped runtime dependency. Selected
Lodash APIs are checked; APIs requiring dynamic code generation remain subject
to Rook's existing policy.

The actual HTTP suite requires 12 outputs shared with Chrome: large classic,
defer, async, ES graph, JSON module, UTF-8 scalars, worst JSON escaping, legacy
decoding, original/gzipped bundle and valid/invalid SRI. Nine native checks cover
AI snapshot/fill/click form POST with bundle-dependent output, exact Origin and
cookie bytes, two simultaneous large resources plus cookie RPC, exact and
exceeded 2 MiB/8 MiB quotas, unchanged AI source limit and fresh-document recovery.
Rust unit tests cover framing, order, replay, stale generation, cancellation and
credit release. These are scoped deterministic checks, not sustained fuzz,
complete WebIDL/library support, an independent security audit or performance
evidence. The pinned Obscura benchmark remains a separate frozen serial run
with shared-output eligibility; these new correctness cases add no performance
win by themselves.

Run `python3 scripts/verify_script_fixtures.py --check`, then
`target/benchmark-env/bin/python scripts/check_script_streaming.py target/release/rook`.
See [validation](VALIDATION.md) for the measured pair and retained reports.
