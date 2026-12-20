# CSS foundation: checkpoint 0.22

Checkpoint0.24 adds native normal-flow geometry and passive glyph-outline SVG.
See [LAYOUT.md](LAYOUT.md) for the supported subset and remaining full-layout/paint
gates; component milestone descriptions below retain their original scope.

An original Rust CSS crate now connects inline/external HTML stylesheets and inline style
attributes to DOM/V8. It provides CSS syntax/value processing, declaration state,
cascade/inheritance, custom properties and partial CSSOM/computed styles. This is
a foundation for layout/paint, not a renderer or full CSS/WebIDL implementation.

## Native state and APIs

`rook-css` handles preprocessing, comments/escapes, identifiers, strings, numeric/
dimension/percentage/hash/URL/function tokens, balanced blocks, declaration recovery,
priority and basic qualified rules. Nested @media uses the explicit native environment; other unknown/group at-rules stay inert. Leading @import has the typed loading path below. Declarations
recognize 60 longhands and margin/padding/border-color/font/font-variant/font-synthesis shorthands. Color processing
covers all 148 standard named colors plus transparent/currentcolor, hex and rgb/rgba.
Lengths cover px/em/rem/percent and absolute/viewport CSS units. Font family/size/weight,
line-height, display/position/overflow/visibility/opacity and the listed box/text
properties have native value processing. Property names/initial/inherited metadata
come from one Rust table; unknown values/properties are dropped.

`element.style` is a live CSSStyleDeclaration for HTML/SVG/MathML, with stable inline
object identity, cssText, length/item/index access, getPropertyValue/Priority,
setProperty/removeProperty and named/camel-case accessors. Private wrapper slots
retain node identity. All declaration parsing, priorities, values, attribute writes
and DOM revisions are Rust-owned. Invalid setProperty is atomic. Native DOM epochs
invalidate retained pending-shorthand state on a direct style attribute change;
CSSOM's own serialization writes preserve that state independently of lossy cssText.
This matters for `margin:var(--m)` followed by a margin-top override.

`getComputedStyle(element)` returns a live, read-only declaration over the supported
property set. Rust applies native selector matching, specificity, source order,
author !important/inline precedence, inheritance/initial/unset/revert, custom-property
substitution/cycle invalidation, currentcolor and relative-unit resolution. Invalid
values after var substitution fall back to inherited/initial values, not an older
cascaded declaration. Unitless line-height and root font metadata survive inheritance
and bounded cache eviction. Actual document-element identity is used after root
replacement. Minimal UA defaults are explicit, not OS font metrics.

Custom properties resolve on the element that declares them. The cascade shares an
unchanged inherited variable map and builds a dependency graph for local overrides.
An iterative walk invalidates every member of a strongly connected component,
including references in fallback arguments. A property outside a cycle can still
use its fallback. Layout and single-property CSSOM reads use the resolved values
without materializing the full declaration list. [CSS variable cycles and inheritance](https://www.w3.org/TR/css-variables-1/#cycles).

CSS.supports recognizes implemented declaration syntax (two arguments or a single
parenthesized declaration). It is not a complete supports-condition/media/selector
parser. CSSStyleDeclaration/Proxy reflection and broader WebIDL remain partial.
Computed styles for `::before` and `::after` use the originating element's
inherited values and variables. Both legacy spellings are accepted. Other
pseudo-element computed styles raise `NotSupportedError`.

## Generated content

A terminal `::before` or `::after` selector contributes to the pseudo-element
cascade. Supported `content` values include strings, plain `attr(name)`, their
combinations and custom-property substitution. `none` and `normal` suppress a
box. Empty strings create styled boxes without text. Stylesheet scope and the
originating element's CSS and attribute revisions apply to each generated box.
[Cascading generated pseudo-elements](https://www.w3.org/TR/css-pseudo-4/#generated-content).

Layout and paint use bounded presentation-only children. They can affect line
wrapping, flex/grid placement and positioned overflow. Hit testing retargets
them to the originating element after testing paint order, clipping and pointer
events. They have no DOM nodes or AI references. The render tree caps generated
nodes at 1,024, the text from any one pseudo-element at 8 KiB and total generated
text at 256 KiB. Counters, quote state, image content, and broader selector
and table behavior remain open.

`scripts/check_generated_content.py` compares native geometry, point targets,
PNG samples, live computed styles and DOM identity. Chromium combines adjacent
strings when it serializes the tested `content` value. Rook and Firefox keep
the individual strings.

## External image masks

Native PNG paint supports one URL image in `mask-image`, with alpha or luminance
mode. It supports border-box positioning, `contain` and `cover`, explicit pixel
and percentage sizes, and repeating or non-repeating placement. A mask applies
to the composed element and its descendants. Geometry and point targeting use
the existing box shapes. Missing or blocked resources leave an empty visual
mask. [CSS Masking Level 1](https://www.w3.org/TR/css-masking/#the-mask-image).

The winning declaration supplies the URL base, including the final URL of an
imported or redirected stylesheet after variable substitution. The worker
queues only matching masks on displayed elements or generated boxes. Requests
use distinct mask credits, the document's CORS origin and the broker's existing
URL, TLS, DNS and redirect checks. They carry no page cookie state. The broker
enforces the intersection of applicable response-header `img-src` lists,
falling back to `default-src` for a header without `img-src`. Meta CSP disables
the feature conservatively in the worker. See [image fetches for CSS masks](https://www.w3.org/TR/css-masking/#security).

During initial navigation, mask discovery waits for the current stylesheet
graph and its load/error events to settle. This coalesces discovery across
sheet deliveries and uses the settled cascade. Document completion still waits
for those mask requests. After completion, later DOM and stylesheet mutations
can trigger discovery at the next document update.

Image bytes use the existing broker image body budget. Native PNG, JPEG, GIF
and WebP image decoders and the passive SVG painter produce alpha and
premultiplied luminance channels in the worker. The document retains at most
32 requested mask assets with an 8 MiB decoded budget. SVG masks use UTF-8 and
a limited static SVG scene without script, external references or document
attachment. Each SVG raster dimension is capped at 192 pixels. Mask paint
uses the existing pixel, layer and memory budgets. Delivery invalidates
previous PNG captures in that session.

The owned three-browser fixture covers a redirected stylesheet import, CSS
variables, pseudo-elements, composition, position, repetition, luminance and
anonymous CORS. The owned broker checks cover denied redirects and cookie
omission. Multiple layers, mask shorthand for external images, alternate
origin and clip boxes, local/external SVG element references on HTML masks,
non-HTTP image URLs, image animation, complete CSP source syntax and passive
SVG export of CSS masks remain open. The legacy local SVG `mask` attribute
continues through the vector paint path.

## Selectors, sources and invalidation

The existing native selector engine is shared with CSS: type/universal/ID/class,
attribute presence/equality, descendant/child/group selectors, plus root/empty/
first-child/last-child/only-child. Selector lists with an invalid/unsupported member
are ignored as a whole. Escaped CSS identifiers are tokenized, but the DOM selector
subset still limits selector escapes, Unicode names, combinators and functional
pseudo-classes. This is not Selectors/WPT conformance.

Connected HTML style/link nodes and null-namespace style attributes are supported.
Template/detached stylesheet content is inactive until moved into the document.
Style text, class/attributes and tree changes invalidate computed/matching caches
through native DOM revision. Separate native document identity prevents cache reuse
between documents with equal revisions. Host state is per realm/session and drops
on navigation/close. CSSOM mutation advances DOM revision and cannot preserve an
old AI ref. AI actions/snapshots still describe semantic DOM, not visual hit testing.

## Bounds and authority

| Bound | Value |
| --- | --- |
| CSS source per parse / total applied sheets | 256 KiB / 256 KiB |
| Accepted finite numeric magnitude / z-index range | 10^12 / signed 32-bit |
| Tokens per parse / nested block depth | 65,536 / 64 |
| Declarations per list / qualified rules per document | 4,096 / 1,024 |
| Selector work and cascade/substitution work | Each bounded at 4,000,000 units |
| Custom properties per computed element | 1,024 |
| Custom-property name and value bytes per computed element | 256 KiB |
| Individual variable expansion | 256 KiB source and serialized bytes / 65,536 tokens / 64 fallback levels |
| Computed cache | 128 nodes / estimated 1 MiB with shared variable maps counted once |
| Retained CSSOM state not reconstructible from cssText | 128 nodes / estimated 256 KiB string bytes |

CSS uses no new unsafe code or worker OS authority. Link stylesheets and leading
@import use the typed broker described in STYLESHEETS.md. URLs in custom values
are opaque; font/image/cursor resources remain inactive.
Existing mandatory macOS worker sandbox, IPC/watchdogs and DOM allocation budget
remain. Parser/work/string estimates are prototype bounds, not hard native/RSS/
ArrayBuffer/CPU caps or independently audited production isolation.

## Evidence and limitations

The owned CSSOM corpus uses the real native broker/worker and independent fresh
Chrome profiles. It records two reference differences: Rook's shorthand
removeProperty returns the pre-removal value as specified, while Chrome159 returns
an empty string; Rook reparses even a repeated identical style attribute value,
while Chrome159 retains the pending shorthand state in that case. Neither is a
conformance or speed win. Exact results and current counts are in VALIDATION.md
and reports/latest/css-correctness.json. Native probes check revision/ref invalidation,
realm/session isolation, no unsupported font/image/cursor IO, specific quota rejection and recovery.
Two thousand malformed CSS inputs are bounded smoke, not sustained fuzzing.

`scripts/check_css_custom_properties.py` compares a 321-property chain, inherited
overrides, computed style after mutation, two rectangles and three paint and hit
points in Rook, Chrome and Firefox. The Rook MCP client also clicks inside the
variable-sized box. Rook and Firefox invalidate all three members of the fixture's
branching cycle. The pinned Chrome build resolves one member using its fallback.

Layout-dependent resolved values (auto/percentage sizes, line boxes/font metrics),
constructed stylesheets and CSSRule/CSSStyleSheet APIs, full media/
supports/layers/keyframes/nesting, full selectors/pseudo-elements, hsl/modern color
spaces/light-dark/color-scheme, calc/functions, logical vi/vb units, full font grammar,
registered custom properties, logical/shorthand coverage,
Full SVG presentation/paint/shadow styles, animations/transforms and full layout/render/hit testing
and full UA/WebIDL/task behavior remain open. getComputedStyle is partial and must
not be used as proof of geometry or screenshots. CSS.supports syntax acceptance
does not demonstrate layout support, including flex/grid.

External sheet/import ordering, policy and native isolation evidence are described
in [STYLESHEETS.md](STYLESHEETS.md).

Run the current native AI example with `python3 examples/styles.py artifacts/rook`.
It fills/clicks, updates DOM/class/style and verifies computed color/padding/margin,
printing Hello Rook. Benchmark compares these exact outputs; a different output is
a capability diagnostic, never a speed win. Full goal remains active.

Primary algorithm references: [CSS Syntax](https://drafts.csswg.org/css-syntax-3/),
[CSS Cascading and Inheritance](https://drafts.csswg.org/css-cascade-5/),
[CSSOM](https://drafts.csswg.org/cssom/).

[VIEWPORT.md](VIEWPORT.md) specifies native viewport control, media grammar, MQL lifetime/events, bounds and Chrome evidence.

[FONTS.md](FONTS.md) specifies shorthand expansion/reset, independent state, declared reference differences and missing shaping/rendering.

Checkpoint0.25 adds `overflow` as a one/two-value shorthand over overflow-x/y,
including variables/pending state, priority, serialization, removal and computed
axis coupling. Four owned CSSOM cases extend the corpus to47,45 shared outputs;
the two existing declared reference differences remain. Layout uses the paired
computed values; SVG clipping and scrolling are still explicit unsupported modes.

The current [Overflow3 draft](https://drafts.csswg.org/css-overflow-3/#overflow-properties)
and installed Chrome preserve clip when paired with a scrollable axis. The old
native clip-to-hidden computation has been removed; visible still computes to auto
when paired with a scrollable axis. This changes computed values, not the explicit
lack of scroll/clip painting in the present renderer.

Checkpoint0.26 has72 longhands/10 shorthands, adding flex direction/wrap/factors/
basis/order, justify/align properties, row/column-gap and flex/flex-flow/gap. Seven
new owned CSSOM contracts extend the corpus to54/52 shared outputs. Computed flex
item blockification is native. Used layout support and its limits are documented
in [FLEX.md](FLEX.md); syntax support alone is not a full layout claim.

Checkpoint0.30 has82 longhands/ten shorthands, adding nine solid SVG fill/stroke
properties and pointer-events. Native SVG presentation attrs join the cascade;
currentColor stays dependent through inheritance. SVG style/import and local-use
virtual-parent styles share the native machinery. See [VECTORS.md](VECTORS.md)
for paint/hit bounds and unsupported syntax/graphics. Full SVG/CSSOM/paint parity
remains open.
