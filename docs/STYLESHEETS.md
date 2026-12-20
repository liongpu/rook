# Typed CSS resources: checkpoint 0.20

Checkpoint0.24 adds native normal-flow geometry and passive glyph-outline SVG.
See [LAYOUT.md](LAYOUT.md) for the supported subset and remaining full-layout/paint
gates; component milestone descriptions below retain their original scope.

Original Rust code now loads connected HTML link stylesheets and leading @import
graphs through the trusted HTTP broker. The sandbox worker still has no network,
file or process authority. This extends computed CSS; geometry/rendering remain open.

## Loading and lifecycle

The existing resource carrier has a native ResourceKind discriminator. Script and
stylesheet grants use disjoint tokens (1..16 and 17..48). The broker checks kind,
module flags, generation, one-use credit and its own document policy before IO.
CSS cannot enter the script-only fetch API or be compiled as JavaScript. Both
kinds share the existing two-thread bounded broker pool. The worker's DOM metadata
is native; page getters cannot forge grants.

HTTP/HTTPS CSS inherits URL/port/all-answer DNS/private-IP checks, peer pinning,
TLS verification, downgrade/redirect policy and response/deadline bounds. Each
response is at most64 KiB in both encoded and decoded form, with strict
text/css MIME. See RESOURCE-ENCODING.md for BOM/header/charset/environment
selection and per-import encoding identity. Root link
crossorigin and SRI are checked before source delivery. Same-origin crossorigin
requests carry Origin too; imported CSS uses no-cors, relative to the parent final
redirect URL. Link SRI is not inherited by imports. Full credentials/cookies,
referrer, origin-clean metadata and full CSP directives remain future work.

The loader supports rel=stylesheet (excluding alternate), the disabled attribute/reflection, type=text/css,
native media queries (VIEWPORT.md), and imports with string/url/escaped URL syntax before the
first qualified/other at-rule. Unsupported conditional/layer imports are skipped.
Nonmatching link media is fetched and delays load but does not apply or block
classic scripts. Media mutation updates existing loaded sources. Detach/disable/
href changes retire the old root; late replies cannot discover its imports or
apply its rules. A retiring transport may finish within the existing deadline.

Parser-created enabled matching sheets delay following classic/defer/module
execution; async scripts keep their async behavior. A body link pauses parser
progress while pending, while a head sheet alone does not delay DOMContentLoaded.
The window load event waits for owned graphs and element events. Parent rules are
hidden while imports are pending, then imports apply before parent rules. Cycles
are cut and duplicate import URLs within a root share discovery. Failed critical
imports fire error on the parent; its own successfully loaded rules still apply.
State changes/load events/timers/modules are processed while AI is idle, and sheet
application advances the native DOM revision so stale AI refs fail before action.

## Independent bounds

| Bound | Value |
| --- | --- |
| CSS HTTP attempts per document | 32, separate from 16 script/module attempts |
| Per response | 64 KiB UTF-8 source |
| Broker delivered CSS source per document | 256 KiB, atomic shared counter |
| Worker lifetime source including inline versions and received CSS | 256 KiB |
| Stylesheet versions per document | 128 |
| Applied graph sources per root | 128 |
| Total applied document sources | 256 KiB, plus existing 1,024-rule/work limits |
| URL / integrity metadata | 4,096 bytes / 64 KiB |

Failed MIME or SRI bodies consume attempt credit. The maximum transport body
budget is 32 x 64 KiB per document. The delivered-source allowance includes
canceled replies in the current realm. Fresh documents and sessions have
separate stylesheet state. These are logical bounds on work and bytes.

## Response Content Security Policy

The broker uses enforced headers from the final navigation response. It checks
`style-src-elem` for links, imports and inline style elements, and
`style-src-attr` for style attributes. Both fall back to `style-src` and then
`default-src`. Repeated and comma-separated policies intersect. Report-only
headers leave permissions unchanged. Inline style elements and attributes
require `'unsafe-inline'` in each applicable list. A nonce or hash requirement
disables that inline allowance. This subset includes inline SVG style elements.

The broker checks every external CSS destination, including redirect targets
and imports, before network I/O. Supported source expressions include exact
`'self'`, HTTP(S) schemes, and exact DNS hosts with optional scheme and port.
Paths other than the root, wildcard hosts and ports, IP host expressions,
HTTP-to-HTTPS source matching upgrades, inline nonces and hashes, CSP reporting,
and CSSOM setter exemptions are outside this subset. When the response requires
`upgrade-insecure-requests`, Rook denies cleartext CSS. The parser and renderer
continue to enforce independent URL, transport and resource limits. Late
nonempty meta CSP conservatively retires stylesheet graphs and blocks inline
CSS application. Already executing bounded responses can finish and their
retired results cannot apply or discover new imports.
[Content Security Policy Level 3](https://www.w3.org/TR/CSP3/#directive-style-src-elem).

## Evidence and omissions

benchmarks/stylesheets.json contains 36 real HTTP cases. Both Rook and Chrome
meet their recorded expected outputs in 36/36; 35 are shared. The explicit strict
MIME difference is same-origin CSS text served as text/javascript without nosniff:
Chrome159 applies it, Rook rejects it. This is a deliberate prototype policy, not
a security/conformance win. The corpus checks graph/redirect bases, CORS/Origin,
SRI, import failure/cycles, head/body scheduling, async/module ordering, dynamic
mutations and retired sources. Native probes separately check actual policy IO,
old generation/CSP, idle native refs and specific quota rejection/recovery.

Run `scripts/check_stylesheet_csp.py` against the broker and worker to check
computed values and request counts on owned HTTP fixtures. The reference mode
checks computed values in Chrome and Firefox.

CSSStyleSheet/CSSRule/.sheet APIs are deferred until broker origin-clean metadata
can support cross-origin access checks. Fonts/images/cursors, full media,
full encoding conformance, alternate sheet selection, cache behavior, full loading tasks,
layout/paint/hit testing, WPT and independent review remain open.

Run python3 examples/stylesheets.py artifacts/rook for an owned HTTP page with
two CSS resources, native AI fill/click and computed-output assertions. The warm
external-css-import profile captures both fresh/no-store CSS files and requires
identical output before comparative metrics. Unsupported baseline behavior is a
capability diagnostic; no shortcut output or evaluator transport is substituted.

Algorithm references: [HTML style blocking](https://html.spec.whatwg.org/multipage/semantics.html),
[stylesheet links](https://html.spec.whatwg.org/multipage/links.html),
[CSS imports](https://drafts.csswg.org/css-cascade-5/#at-import).
