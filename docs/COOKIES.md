# HTTP cookie state checkpoint 0.38

Each AI session is one private ephemeral browser context. The trusted Rust broker
owns its cookie jar across navigations and idle work; session close deletes it.
Cookie IPC never serializes the full jar or HttpOnly values into the V8 worker;
native response-header filtering excludes raw Set-Cookie headers.
No disk persistence, shared multi-window context or third-party privacy settings
are provided in this checkpoint.

Only a successful native HTTP(S) document fetch grants document.cookie authority.
The broker's final response URL determines the host/path/site. Metadata-only load,
about:blank and file documents throw SecurityError; page location/base/prototype
changes cannot select another jar or origin. The same private provenance field
used by Web Storage is skipped in serialization and rejected as client input.
Native page navigation carries its actual source site; trusted AI navigation acts
as a browser-initiated top-level navigation. Source/redirect state is not accepted
from JavaScript.

The original Rust store implements host-only and Domain cookies, URL/IDNA
canonicalization, path matching/defaults, creation order, expiry/Max-Age precedence,
Secure, HttpOnly, case-insensitive security prefixes, SameSite and Partitioned
cookies. Matching literal IP Domain attributes canonicalize to host-only; they
cannot widen IP scope. Secure loopback/localhost trust is explicit and never
changes TLS certificate verification. Nonsecure writes cannot overlay matching
Secure cookies; scripts cannot create, replace or delete HttpOnly cookies.

Schemeful site and Domain rejection use the complete pinned ICANN and PRIVATE
Public Suffix List, including wildcard/exception rules. The unmodified source,
MPL2 notice and official CC0 test corpus remain in the repository. Build-time
URL IDNA conversion emits immutable sorted ASCII rule tables; no download or
runtime rule-map parsing occurs. The [provenance manifest](../build/public-suffix.json)
and offline `verify_psl.py` gate pin every upstream byte. PSL changes require a
reviewed source update and rebuild.

SameSite Strict requires the source site to match. Lax allows safe top-level
navigation; Default additionally has a 120-second grace for unsafe top-level
navigation. None requires Secure. Cross-site redirect taint remains conservative
through the redirect chain. Partitioned cookies require Secure and use the current
top-level schemeful site; resources use their owning document's site. There are
no frames or complete ancestor/site-for-cookies lifecycle semantics yet.

All navigation, form, script/module, stylesheet and image sends use the same
context jar and native per-hop policy. Fetch credentials omit excludes send and
response processing, same-origin requires native same-origin eligibility, and
include allows eligible cross-origin cookies. Credentialed CORS requires exact
ACAO and ACAC:true; wildcard methods, headers and exposed names do not grant
credentialed wildcard authority. Preflight permission keys separate credentials
include. OPTIONS never sends cookies or processes Set-Cookie. Eligible response
cookies are processed before CORS/MIME/status/body filtering, so a CORS error can
still have an HTTP-state side effect. Aborted/revoked jobs cannot mutate the jar
when a delayed response arrives.

Synchronous document.cookie reads/writes use a private generation/consecutive-token
IPC request and a dedicated single-reply lane. There is no stale mirror. Values
are converted before Rust host borrows, then checked against the broker's actual
document grant. Reset drains preceding operations until its reply barrier and
revokes the old grant before another document; no-grant, replayed and post-reset
messages terminate the worker. Three actual child IPC probes exercise these
checks. Input commands and parent deliveries have 96 bounded slots to admit
accepted resource deliveries while a synchronous cookie callback owns V8; the
cookie reply is routed outside the worker's main command queue. The reply deadline
is 150ms; existing V8 watchdog, parent deadline and frame bounds still apply.
These are accounting/deadline bounds, not hard native memory/CPU isolation.

| Scope | Bound |
| --- | --- |
| AI session | 512 cookies, 256 KiB estimated retained cookie bytes |
| Registrable site and partition | 180 cookies |
| Each cookie | 4,096 name+value bytes, 1,024 attribute-value bytes |
| Raw setter and outgoing Cookie header | 16 KiB each |
| Expiry | 400-day maximum lifetime |
| Document cookie RPC | 4,096 reads/writes, renewed by navigation |

Expired entries are purged; site/global eviction prefers nonsecure entries then
least recently used entries. Oversize/invalid assignments are ignored; operation
budget exhaustion throws recoverable QuotaExceededError. Header truncation keeps
whole pairs in path/creation order. Cookie values retain raw HTTP octets; the
non-HTTP getter decodes UTF-8 with replacement, and DOM setters encode UTF-8.
The [HTML cookie algorithms](https://html.spec.whatwg.org/multipage/dom.html#dom-document-cookie)
are the encoding reference. Measured Chrome159 has two declared reference
differences: its getter returns empty for the owned non-UTF8 server cookie, and
its lone-surrogate setter produces no visible cookie. Rook retains replacement
characters. The report records both outputs; these two cases are not parity wins.

The owned corpus has 43 actual HTTP cases, 41 shared expectations, against fresh
Rook sessions and disposable Chrome contexts. Authority checks cover session and
port behavior, opaque metadata, private provenance, redirects/base/prototypes,
idle and pre-navigation writes, cross-site SameSite/CHIPS, resources, abort/close,
private bridges and exhausted/renewed operation credits. A deterministic 4,096
malformed-input native corpus checks jar/wire invariants; this is not sustained
fuzzing. Public HTTPS smoke verifies a Secure Strict script cookie survives a
real Example Domain navigation.

`python3 examples/cookies.py artifacts/rook` runs an owned sign-in form. AI fills
and submits it; a 303 response sets an HttpOnly session cookie. AI then clicks a
button that calls an authenticated API with a separate readable CSRF cookie,
checks Hello Rook, logs out and verifies the protected page becomes unauthorized.
Every request/body/header is captured by the fixture. This is functional evidence,
not a newly eligible comparative Obscura performance profile. Full existing cold,
two independent warm, old/new A/B and native PNG measurements are rerun.

Still required: durable/encrypted profiles and data-management UI, complete
frames/origins/agent clusters, cookie accessibility/third-party privacy lifecycle,
HTTP authentication/cache/referrer policies, complete RFC/WPT/Fetch/WebIDL,
process-per-site isolation, V8 heap sandbox build, hard native quotas, sustained
fuzzing, independent audit, platform signing/update/release gates and whole-web
compatibility. The full browser goal remains active.
