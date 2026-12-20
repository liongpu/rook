# Explicit Rustls transport

Rook 0.51 retains the broker's existing Rustls configuration: AWS-LC provider,
safe default protocol versions, Mozilla roots from the locked `webpki-roots`
package, and no client certificate. The checked HTTP client supplies that exact
configuration through Reqwest's `tls_backend_preconfigured`.

Reqwest 0.13.5's `rustls-no-provider` feature also enables its platform verifier,
although Rook never selects that verifier. The development macOS broker therefore
linked Security and CoreFoundation. A local source patch removes that unused
feature closure. It does not replace Reqwest's HTTP implementation or change the
preconfigured Rustls connector/certificate-validation code.

## Source and patch scope

The 47 registry source files are retained in `vendor/reqwest-0.13.5` from archive
SHA-256 `16a1cfa75cc186dd73d5818e510e042e40927bccc9c236b061cea97e1eb08029`,
upstream revision `de55373434f07f42926599dbb5a88550d8e55112`.
`build/reqwest-source.json` records original and current hashes; the unmodified
copies of all three patched files are in `vendor/upstream-reqwest-0.13.5`.

- `Cargo.toml` adds `rustls-preconfigured = ["__rustls"]`.
- `src/async_impl/client.rs` excludes the generic Rustls configuration branch in
  this mode and returns a builder error if the caller omits an explicit backend.
  The now unused implicit provider helper is excluded in this mode.
- `src/lib.rs` permits dead generic TLS option helpers only within the existing
  TLS module when this feature is active.

All other source bytes, including the `BuiltRustls` connector, remain upstream.
The root Cargo patch selects this exact path/version; `rook-net` enables only
`blocking`, `rustls-preconfigured` and `gzip`, with default features disabled.
23 registry records leave the lockfile. Remaining versions/checksums and
dependency edges stay unchanged except Reqwest's source/feature closure.
The original errno/windows-sys edge is retained.

`scripts/verify_reqwest.py --check` works offline and under Python `-O`. It checks
the entire source inventory, reconstructs the allowed three-file patch, checks
the original broker TLS-constructor/request sections and pins test fixtures.
Build, formal validation and post-clean validation run it. Vendor files are
included in checkpoint and all performance-harness input fingerprints.

## Behavioral gates

Two native Rust tests require:

- No configuration, an explicit generic backend, an unknown preconfigured type,
  and dangerous generic certificate/hostname options all fail to build a client.
- Actual loopback TLS 1.3 and TLS 1.2 succeed with an owned test CA. An untrusted
  root, wrong IP SAN and expired leaf fail before HTTP is received. Positive
  cases replace roots only inside the test's private broker instance.

The public test server key and five certificate/key files are under
`crates/rook-net/data/tls-fixture`, included only by `cfg(test)`. They are never
production credentials or production roots. Generation commands, named P-256
parameters, config and byte hashes are retained in `build/tls-fixtures.json`.
The linkage gate also requires these exact files to be absent from both release
executables. Existing self-signed HTTPS rejection and public HTTPS workflows run
separately with the production broker configuration.

`reports/latest/transport-tls.json` retains the resolved feature graph and macOS
executable libraries. The broker links libiconv/libSystem and the worker links
libSystem on this host. This is not a cross-platform build claim.

## Connections within a checked fetch

A broker fetch can keep one idle connection for the most recent approved
route. A subsequent redirect hop or the actual request after a CORS
preflight can use it when the origin and freshly validated address list match.
The broker authorizes each hop before sending, checks the connected peer in
the reply and applies the remaining time budget to each request. Each
operation owns its transport through body completion.

Redirect and preflight bodies are skipped. An empty response can leave the
connection eligible for the next request. A response with an unread or unknown
body ends reuse for that client. The owned TLS regression checks that a
bodyless redirect reuses its connection, a new fetch opens its own connection,
and a redirect with an unread body opens another one. [HTTP/1.1 persistence](https://www.rfc-editor.org/rfc/rfc9112.html#name-persistence)

## Performance and remaining work

The macOS measurements for `b0c9ffb` use five same-origin HTTP/1.1 redirects
followed by one HTML page. Each workload checks all six GETs and the final DOM.
Across both warm run orders, current Rook and pinned Obscura v0.2.9 each used one
TCP connection per workflow. The previous Rook build (`d127e3a`) used six.

| Warm run with no artificial response delay | p50 (ms) | p95 (ms) | Median tree CPU (ms) | Median sampled peak tree RSS (MiB) | Workflows/s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Current Rook in the paired Obscura runs | 2.84-2.88 | 3.88-4.14 | 2.03-2.05 | 26.80-26.84 | 404.90-426.81 |
| Obscura v0.2.9 | 4.20-4.33 | 5.09-5.45 | 3.59-3.69 | 23.62-23.64 | 258.48-260.01 |

In the separate paired Rook runs, p50 moved from 3.35-3.52 ms to 2.76-2.85 ms.
With a 25 ms wait before the final response headers, Rook's p50 in the Obscura
runs was 38.45-38.69 ms and Obscura's was 41.04-41.24 ms. Cold startup p50 stayed
near 21 ms with zero artificial delay and the change had mixed effects across
the three cold delay settings. Chrome and Firefox matched the final DOM and all
six requests in a separate correctness check. Local evidence is under
`reports/redirect-transport/`. On public HTTPS, both Rook builds rendered the
Zig Wikipedia article and hit the selector work limit on the MDN Web API index.

Use the latest [validation](VALIDATION.md) and raw independent warm/cold runs for
RSS, CPU and latency. A smaller dependency graph or vmmap physical footprint is
not a measured RSS win. RSS is sampled across the complete process tree and can
double-count shared pages; do not replace it with a different metric mid-run.

This fork needs review and reapplication on each Reqwest security update. Update
the exact upstream provenance and canonical patch verifier together, then rerun
native TLS, policy/authority, public HTTPS and frozen benchmark gates. Neither
source pinning nor these owned tests establish full TLS interoperability,
independent security review, sustained fuzz coverage, hard native CPU/RSS caps
or readiness for production. The full browser goal remains active.
