# Virtual CSS viewport and media: checkpoint 0.22

Checkpoint0.24 adds native normal-flow geometry and passive glyph-outline SVG.
See [LAYOUT.md](LAYOUT.md) for the supported subset and remaining full-layout/paint
gates; component milestone descriptions below retain their original scope.

A native Rust environment now drives viewport lengths, link/style media, nested
@media and matchMedia in the original browser core. It is an explicit virtual
CSS context, not OS screen discovery, pixel rendering or geometry/hit testing.
Font shorthand/value state is now supported (FONTS.md); font loading/metrics and full layout remain open.

## Trusted AI control

The new fifteenth MCP tool is rook_set_viewport(session,width,height); NDJSON uses
set_viewport with the same arguments. A loaded session is required. Each dimension
must be an integer 1..16384 CSS pixels. Invalid input is rejected before page mutation.
Default size 1280x720, fixed devicePixelRatio 1. The selected size persists across
load/navigation in that session and starts at default in a new session. Replies
include native viewport metadata. A resize invalidates AI refs, clears native CSS
caches through DOM revision, recomputes styles and invokes resize then relevant
MediaQueryList change events. Setting the same size emits no new resize/change.
All ordinary page operations still renew the broker snapshot epoch.

Attached iframes follow the containing frame's content box by default. An
explicit viewport command on the child supplies a manual size override.
[Iframe viewport synchronization](IFRAME-SESSIONS.md#parent-png-and-point-input).

Both broker protocol and native CSS validate dimensions; pages cannot set the
native environment by changing window.innerWidth, JSON/prototypes, or matchMedia.
The global innerWidth/innerHeight getters expose that environment. They are not
full Window/Screen/WebIDL APIs. This prototype dispatches resize/media events as
part of the trusted action; it does not implement browser rendering-task scheduling.

## Implemented CSS and media subset

CSS lengths accept vw/vh/vmin/vmax and sv*/lv*/dv* width/height/min/max variants.
They resolve in font sizes/line height and supported box properties, including
inherited rem and custom-property substitutions. Without dynamic browser chrome,
small/large/dynamic viewport sizes coincide. Writing-mode logical vi/vb, calc and
layout-dependent percentage/auto/used values remain open.

Native media evaluation handles screen/all/print/unknown media types, not/only,
comma lists, parenthesized conditions, homogeneous and/or groups and nesting.
Known numeric features include width/height, aspect-ratio, resolution, color,
color-index/monochrome and discrete grid, with min/max and one/two-sided numeric
ranges where appropriate. Length queries use initial 16px em/rem, not author root
font size. Unknown/invalid feature values preserve the unknown truth state under
negation; evaluation uses three-valued logic. CSS syntax-invalid queries do not match.
The partial CSSOM serializer canonicalizes implemented media syntax and preserves
general-enclosed text. Full grammar, function/general-enclosed forms, infinite
resolution, encoding and every CSSOM serialization edge are not conformance claims.

The fixed virtual desktop profile is 1dppx/8-bit color, fine pointer/hover, light
color scheme, no reduced-motion/transparency/contrast preference, no forced/inverted
colors and standard dynamic range. These are explicit prototype settings, not
assertions about the user's physical display/input devices or accessibility choices.
There is no host probing or additional OS/network authority.

Matching media on connected link/style nodes and nested @media use the same native
environment. An already fetched link toggles application on resize without refetch.
Unknown at-rules stay inert. Conditional @import media beyond empty/all/screen is
still unsupported by graph discovery; fonts/images/cursors also remain inactive.
See STYLESHEETS.md for transport/lifecycle policy and its existing limitations.

## Bounds and evidence

Queries are at most 4096 UTF-8 bytes, evaluator/shape recursion 32, with the existing
CSS token/block/source/work limits. Nested rules retain source order and a 1024-rule
parse allowance including inactive media branches. MediaQueryList wrappers have a
128-object lifetime allowance per realm; navigation drops them. Syntax errors
produce false matching; native query byte-budget violations invalidate the realm,
with fresh-document recovery tested. The JS wrapper count raises RangeError.
No pixel buffers are allocated by changing a viewport. Hard native/RSS/CPU limits,
full resource isolation and production/audit gates remain open.

benchmarks/responsive-css.json has 65 owned cases with matching Rook/Chrome outputs,
using real MCP control versus fresh-profile CDP at the same CSS dimensions and
explicit light/no-motion-preference settings. It covers query grammar/unknown
logic/negative values/serialization, viewport units, root rem/line-height, media
mutation, resize/MQL events and constructor/brand behavior. Separate 25 native
checks cover schema/bounds, stale refs, session/navigation state, actual CSS HTTP
capture without resize refetch, page forgery, wrapper/byte quotas and recovery.
The existing malformed CSS smoke now also exercises imports, media matching and
serialization. It is not sustained fuzzing or WPT.

Run python3 examples/viewport.py artifacts/rook for a local HTTP stylesheet,
native AI resize/fill/click, computed color/font-size and live MQL assertions.
It prints Hello Rook. Existing Obscura performance contracts remain unchanged for
regression measurement; these new virtual viewport APIs are independently checked
against configured Chrome, not reported as an unequal-configuration speed win.

References: [Media Queries4](https://drafts.csswg.org/mediaqueries-4/),
[viewport-relative CSS units](https://drafts.csswg.org/css-values-4/#viewport-relative-lengths),
[CSSOM](https://drafts.csswg.org/cssom/).

## Boundary fix in0.22

The0.21 repro is fixed: private MQL state keeps the original query separately from
serialized media text. The65th corpus case checks consistency with native stylesheet
matching before/after resize at the close fractional boundary. Native probes retain
the raw false result even when the displayed query rounds to1280px. Exact cross-engine
numeric precision and full CSSOM serialization remain outside this subset claim.
