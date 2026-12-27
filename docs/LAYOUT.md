# Rust normal-flow geometry and passive SVG: checkpoint 0.28

Rook now computes page geometry itself in `rook-layout`. It uses native DOM/CSS,
the configured virtual viewport and actual pinned Noto shaping/metrics, without
WebView/Blink/WebKit or a browser's layout APIs. V8 remains the JavaScript engine.
Inline-blocks now participate as native atomic objects in that same inline/bidi flow.
This is a bounded headless subset, not a complete browser renderer or window.

## Supported path

Block normal flow includes physical width/height/min/max, content/border-box
padding and borders, percentage lengths against the containing block, auto horizontal margins,
positive/negative sibling/parent/empty margin collapse and relative offsets that
preserve the original flow. Basic UA heading/paragraph/list spacing is supplied.
Inline flow collapses spaces across nodes/styles, wraps at Unicode line breaks,
uses real font advances/line baselines, produces per-line/bidi fragments, and handles
explicit breaks and a preserved-newline subset. Pinned regular/bold/italic Noto Sans
and Arabic regular are the same immutable files as Canvas measurement.

Line breaking and intrinsic width measurement use the same shaped glyph advances
as the painter. Width probes skip ink extents and positioned glyph allocation.
During an inline layout pass, a probe can reuse the advance of a complete span
with identical text, font and direction. Partial spans shape in their own text
context. Final line placement still computes glyph positions and ink metrics.

An in-flow block inside an inline ancestor divides the line into runs before
and after that block. The block participates in its containing block's width,
direction and margin collapse. The text and atomic objects retain their own
inline ancestors, and the DOM remains unchanged. Intrinsic sizing counts the
widest run or block contribution. [CSS anonymous block boxes](https://www.w3.org/TR/CSS2/visuren.html#anonymous-block-level).

The native layout exposes each block's border rectangle in the split inline
owner's client rectangles, alongside the inline runs. The tested Firefox
build also exposes individual block rectangles. The tested Chrome build can
combine adjacent blocks into one full-width rectangle. Rook's exposed block
rectangles are excluded from the inline owner's background paint and point hits.
[CSSOM View client rectangles](https://drafts.csswg.org/cssom-view/#dom-element-getclientrects).

`Element.getBoundingClientRect()`, `getClientRects()`, DOMRect/DOMRectReadOnly/
DOMRectList snapshots and `document.elementFromPoint(x,y)` expose this scene.
Snapshots cannot mutate the authoritative native cache. Detached/display:none
nodes have empty geometry. Hit testing considers visible fragments in reverse
subset order, with HTML fallback; it is not complete stacking/scroll/transform
hit testing. Semantic native AI click remains ref-based DOM activation.

Cache validity follows native document identity/revision and style/viewport
changes. A geometry read does not mutate DOM revision, but an AI page response
still expires refs under the existing snapshot epoch rule. Pages cannot bypass
native quotas by overriding wrapper methods. A resource error poisons the realm;
a new load/navigation creates fresh geometry state and recovers.

Explicit NotSupportedError boundaries include general foreign elements,
selected replaced form widgets and inline visual offsets,
unsupported scroll origins and selected advanced font/text features. DOM/CSS
support for parsing a value does not imply that its used layout is implemented.
An absolute or fixed box with auto insets inside an inline flow takes its
static position from a zero-advance anchor in the corresponding line. The
anchor guides positioned layout without generating glyphs or a hit target.
An absolutely positioned box can also use its nearest positioned inline
ancestor in that flow. Its containing rectangle uses the initial and final
non-empty or empty inline fragments, inset by their border widths. The owned
browser fixture verifies the border and padding edges of a single fragment.
Multi-line bidi fragmentation and inline visual offsets remain open.
[CSS static-position rectangles](https://www.w3.org/TR/css-position-3/#staticpos-rect).

Relative positioning of non-atomic inline ancestors remains unsupported.
Intrinsic sizing, line wrapping and PNG/SVG glyph outlines share the resolved
OpenType features on the native font faces. See [font feature settings](FONTS.md#opentype-features-in-layout).

## Text case transformation

`uppercase`, `lowercase` and `capitalize` run on collapsed inline text before
intrinsic measurement, bidi and line breaking. Their glyphs feed geometry, PNG
and SVG. DOM text and semantic MCP snapshots retain the original casing. Pinned
ICU4X data applies locale-specific mapping using the nearest HTML `lang` or XML
`xml:lang`. Capitalization uses Unicode word boundaries across adjacent inline
elements, including decorated spans. Contextual mappings that need characters
from multiple styled spans, full-width and full-size kana remain open.
[CSS Text case transforms](https://www.w3.org/TR/css-text-3/#text-transform-property).

Transformation input, output and Greek accent context scans use the layout work
budget. `scripts/check_text_transform.py` compares each rendered row with its
literal spelling in the same engine. The fixture records the Firefox result for
decomposed Turkish capital I with a dot separately from Rook and Chrome.

## Sticky viewport projection

Native sticky boxes occupy normal-flow space. The view projects top/right/bottom/left
against the nearest scrollport, resolves percentages there, and limits movement
to the containing box. Paint, descendants, clipping and native point hits use
the same projected offset. The fixture covers viewport scrolling, nested
scrollports, grid items, clipping and right/bottom insets. It follows Chrome and
Firefox in constraining grid-item sticky movement to the grid container.
Non-atomic inline boxes, internal table boxes, foreign boxes and passive SVG
sticky export remain unsupported.
[CSS sticky positioning](https://www.w3.org/TR/css-position-3/#sticky-pos).

PNG reuses the compact paint declarations resolved while building the scene.
The cache follows document identity, revision and viewport and shares the
scene's memory budget. Unsupported paint values still fail in the painter, so
they do not prevent geometry reads.

## Inline border boxes

Inline horizontal margin, padding and borders contribute to fitting and intrinsic
widths. Padding percentages resolve against the containing block width. Vertical
padding and borders extend each inline rectangle above or below the font box
without moving the line baseline. Horizontal margins move the pen and stay
outside the paint and hit rectangles. [CSS inline formatting](https://www.w3.org/TR/CSS22/visuren.html#inline-formatting).

Fragments use the default `box-decoration-break: slice` behavior. The opening and
closing decorations occur once across soft line breaks, explicit breaks and
intervening blocks. The PNG painter uses each fragment's border box for solid
backgrounds and solid, inset and outset borders. The passive SVG exporter rejects
painted borders. Decoration cloning, background images and complete mixed-direction
fragment joining remain open. [CSS fragmented borders and backgrounds](https://www.w3.org/TR/css-break-3/#break-decoration).

`scripts/check_inline_decoration.py` compares client rectangles, paint pixels and
point hits in the three engines, and activates a chip through its native PNG border
in Rook. Chrome and Firefox report different intermediate block rectangles when
a block interrupts an inline. Rook matches Firefox's rectangle. Both references
include the anonymous wrapper in the inline owner's hit area. Rook only hits the
inline fragments and the actual child block.

## Frame boxes in the parent document

Rook lays out an HTML iframe as a replaced box in its parent. The default
content dimensions are 300 by 150 CSS pixels. Dimension attributes supply
presentational width and height, including legacy percentage and length syntax.
CSS declarations and box sizing apply through the normal cascade. The default
inset border and the legacy frameborder hint affect the border box, while the
client area stays inside it. [HTML embedded content rendering](https://html.spec.whatwg.org/multipage/rendering.html#embedded-content-rendering).

The parent can observe and hit-test the frame element and scroll a containing
scrollport. The geometry fixture uses manual attachment mode and verifies
that a parent-only capture draws the frame box without requesting children.
In automatic mode, the parent PNG includes loaded child surfaces.
[Isolated iframe sessions](IFRAME-SESSIONS.md).

## HTML list markers

Normal-flow list items generate an outside marker aligned with the first content
baseline or an inside marker participating as an atomic inline box. The list
owner assigns ordinals in tree order. Hidden items with `display: none` are
skipped, nested lists have separate counts, and HTML `start`, `reversed`, `value`
and legacy `type` contribute to the native result. The CSS cascade supports
position, solid/hollow bullets and squares, decimal and zero-padded numbers,
Latin letters and Roman numerals. Numeric and alphabetic markers use pinned fonts.
Bullets, rings and squares are native vector shapes. [HTML lists](https://html.spec.whatwg.org/multipage/grouping-content.html#the-li-element),
[CSS Lists](https://www.w3.org/TR/css-lists-3/).

Generated markers retain their owning element for painting and point activation.
Outside marker hits do not add a DOM client rectangle, and inside markers move
and clip with the list item's content. DOM text and semantic snapshots retain
the authored content. Marker traversal and glyphs use the existing work and
layout resource accounting. Marker images, author `::marker`, custom CSS
counters and full writing-mode and quirks behavior remain open.

## CSS Grid layout

The native scene includes block and inline grids with finite track lists,
integer `repeat()`, `fr`, `minmax()`, `fit-content()`, intrinsic track
sizes and gaps. The grid planner handles named template areas, numeric
placement and spans, implicit tracks, dense or sparse row/column flow,
order, and in-flow `display: contents` children. The placed elements keep
their DOM identities for geometry, paint, hit testing and activation.
Grid sizing supports commonly used stretch, start, end, center and
distribution alignments. It uses native font metrics for text items.

A cyclic percentage width on a compressible control or replaced element
contributes its fixed length at min-content sizing. The final item width
resolves against its allocated track. Padding, borders and explicit minimums
still constrain the contribution. Cyclic maximum widths compress images and
SVG in this implementation. Form controls follow the interoperable maximum
width behavior tracked by the CSS Working Group. The opposite-axis minimum
transferred through an intrinsic aspect ratio follows the sizing draft, and
the owned fixture records differences from the pinned browsers.
[CSS intrinsic contributions](https://www.w3.org/TR/css-sizing-3/#cyclic-percentage-contribution),
[CSSWG compatibility issue](https://github.com/w3c/csswg-drafts/issues/6348).

Each axis is capped at 128 tracks, including implicit tracks. Placement
cells and track work are charged to the scene budget. The grid algorithm
is a bounded subset of CSS Grid. Named line lists, automatic repetition,
template and auto-track shorthands, subgrid, baseline group alignment, exact cyclic percentages, and the complete intrinsic/spanning and stacking algorithms
remain open. Computed style exposes the native declared track model.
[CSS Grid Level 2](https://www.w3.org/TR/css-grid-2/).

The owned Grid fixture compares coordinates, paint samples, hit testing
and grid reflow with Chrome and Firefox. Native point activation uses
the same PNG frame.

## Positioned layout and paint

Absolutely positioned native boxes use the padding box of the nearest
positioned ancestor or the initial containing block. Fixed boxes are anchored
to the viewport. Positioned descendants never participate in normal-flow sizing
or Grid placement. Grid line placements can supply the edges of an absolute
containing block when the Grid container establishes it. The dimension parser
supports bounded `calc()` arithmetic on physical sizes and insets, with
percentages resolved against the final containing block. Arithmetic uses up to
128 tokens and 16 nested groups.

Paint and native hit testing share positioned, z-index and opacity ordering.
The hit-order pass caps temporary layer paths at 8 MiB.
The view projects fixed boxes independently of document scroll and clips
absolute boxes through the containing-block chain. Owned fixtures compare
positioned block, Grid and Flex geometry, negative and positive stack levels,
scrolling, pixels, hit testing and native PNG activation with Chrome and Firefox.

Inline containing blocks and offsets, inline static-position fallbacks,
sticky paint, transform-established containing blocks, and full CSS stacking
remain open. Native passive SVG export has a separate positioned-layout boundary.
[CSS Positioned Layout Level 3](https://www.w3.org/TR/css-position-3/).

## HTML table layout

Native regular HTML tables use a bounded grid with row groups, column hints,
cell padding and spacing, and row and column spans. A fixed layout uses the
explicit table width, column widths and first-row cell widths. The automatic
layout uses intrinsic text and box widths from the existing cell formatter.
The automatic width distribution is a subset of the [CSS table layout model](https://www.w3.org/TR/CSS22/tables.html#width-layout).

Captions are placed before or after the grid. The bounding rectangle includes
the caption, while the table's background and border paint cover the grid.
The CSSOM client rect list exposes the grid and caption separately. The
installed Firefox build does the same, while the installed Chrome build
returns a combined rectangle for the fixture. Row or column mutations rebuild
the native scene. Spans and allocated rows, columns and cells are bounded.

Separate borders and collapsed borders share cell layout. In collapsed mode,
the grid resolves edges from cells, rows, row groups, columns, column groups
and the table. The winning edge supplies half-widths for cell and table
geometry. Native PNG paints the shared edges after the table backgrounds.
A spanning cell suppresses interior edges and a `hidden` border suppresses
its competing edges. The edge map, layout work and emitted rectangles have
separate limits.

The owned collapse fixture compares box and client geometry, solid and double
border pixels, row and column spans, RTL, mutation and native point activation
against Chrome and Firefox. Browser-specific corner joins and dash alignment,
column background layers, CSS anonymous table box fix-up, track visibility
collapse and complete percentage sizing remain open. The separate-border
fixture exercises fixed and automatic sizing, captions, footer ordering and
native AI click after scrolling and observing a cell.

## Atomic inline layout and intrinsic sizes 0.25

Non-replaced `display:inline-block` boxes have fixed/percentage/min/max/auto widths,
physical padding/margins and independent block formatting contexts. Auto width uses
native min/preferred content sizes and available containing width (shrink-to-fit).
Nested blocks/atoms contribute intrinsic widths with cached subtree results;
indefinite percentage contributions are resolved again during actual used layout.
Auto inline margins are zero. Atoms stay indivisible during wrapping and participate
in the surrounding bidi sequence through internal object placeholders. Their native
subtree/glyphs are placed after line baseline calculation; no placeholder glyph or
synthetic DOM text is exposed.

The baseline comes from the last in-flow line, falling back to the bottom margin
edge for empty boxes or scroll-container overflow. `overflow:clip` retains the last-line
baseline; mixed axes retain clip and convert visible to auto when the other axis scrolls,
following the current [Overflow3 model](https://drafts.csswg.org/css-overflow-3/#overflow-properties). Inline ancestors still contribute their own font
struts. Negative atomic margins advance the pen without expanding ancestor inline
boxes to include overflowing descendants. Parent/child cache updates follow the
same native revision policy. Bounded intrinsic caching avoids repeated shaping in
a 100-level nested owned test. Font-sized struts/half-leading are checked against
same-font Chrome, including a twelve-size baseline grid.

This follows the [CSS2 width and baseline model](https://www.w3.org/TR/CSS22/visudet.html#inlineblock-width), with owned reference evidence rather than a full conformance claim.
General vertical-align, full intrinsic/cyclic percentage and language line-breaking
rules, replaced inputs/selects/textareas, full flex, full grid and table layout, and
stacking/clip paint remain open. The native flex subset is in FLEX.md. Styled text buttons can
use the non-replaced path; UA/native widget appearance is not implemented. Overflow
geometry support does not imply SVG clipping: the export continues to reject it.
The visible demo now exercises shrink-to-fit chips and a native inline-block button.

## Trusted AI vector export

NDJSON `render_svg` and MCP `rook_render_svg` take `{ "session": "..." }` through
the shared native broker. The action builds/reads the native scene directly and
exports static backgrounds plus glyph outlines. It does not invoke page JS
getBoundingClientRect/getComputedStyle/JSON or embed page text, markup, font files,
URLs, scripts or foreignObject; checkpoint0.27 adds only strictly validated normalized PNG data URIs. This is passive vector output, not a native
PNG screenshot. The rest of the normal page-response envelope remains unchanged.

The `page.result` string is JSON with exact fields:

```json
{"mime":"image/svg+xml","encoding":"gzip+base64","uncompressed_bytes":123,"revision":1,"viewport":{"width":1280,"height":720},"data":"..."}
```

Use `scripts/svg_preview.py` to decode with expected native revision and viewport
from the same response. It bounds expansion, validates an SVG element/attribute/
paint/path/internal-reference allowlist and rejects active/external content.
Navigation/mutation after capture requires a fresh render. This validator and the
OS SVG rasterizer have not received an independent security audit.

The passive SVG exporter rejects group opacity, positioned stacking, overflow clipping, list
markers and input/textarea/select widgets. Borders, full images, decorations, full
stacking/overlap and modern CSS paint are unfinished. A styled block button with
plain text can be drawn; that does not implement native form widget appearance.

Run `python3 examples/render_svg.py artifacts/rook`. An owned HTTP page is loaded,
AI clicks a native button ref, then the action exports and validates preview.svg.
[Latest PNG review](../reports/latest/preview.png) is produced by macOS sips/ImageIO
from that SVG, with1280x720 bounds checked. The separate [native CPU PNG](RASTER.md)
path added in0.28 paints directly from this scene; no window or full pixel parity
with Chrome is implied. Original source/fixture and font notices are retained.

## Bounds and evidence

### Reclaiming obsolete geometry

The worker checks the DOM revision and scroll-view serial at the end of page
work, including background updates. An obsolete scene releases its decoded
image references before the next operation. A scroll-only change retires the
old view projection and can reuse the scene. Rebuilding also releases the
obsolete allocations before starting the next layout. The accounting counters
continue to cover the entire document lifetime.

`scripts/benchmark_layout_reclamation.py` compares two Rook builds on identical
PNG loads, source changes and geometry. It measures process-tree RSS while new
images are already decoded, before a later geometry read rebuilds the scene.
In two macOS runs, each browser loaded three 1536 by 1024 PNGs, cleared those
sources and decoded two replacements while leaving the page open. Median
settled RSS at that milestone was 67.52-67.53 MiB on the previous Rook build and
55.33-55.34 MiB on the current build. Each version completed 86 matching
workflows per run, including warmup, and returned the same rebuilt geometry.
The raw timings, CPU, memory samples and request counts are under
`reports/active-page-memory/`.

| Work/state | Limit |
| --- | --- |
| Layout visits/work | 4 million |
| Shaped UTF-8 input | 4 MiB/build |
| Fragments / glyphs / lines | 16,384 / 65,536 / 4,096 |
| Scene accounting / computed style cache | 16 MiB each |
| Cached text advances / shaped metrics | 256 KiB each per layout build |
| Coordinate magnitude | 10 million CSS pixels |
| Builds / geometry reads per document | 128 / 4,096 |
| Successful shaped input per document | 16 MiB |
| Existing font call | 16 KiB / 4,096 scalars / 256 runs |
| SVG raw / gzip / existing result | 192 KiB / 44 KiB / 64 KiB |
| Export viewport / glyph outlines / outline path | 4,194,304 pixels / 2,048 / 16 KiB |

These are cooperative native accounting limits. Font intermediates and hard
native/ArrayBuffer/RSS/CPU caps remain open. Existing broker deadlines, OS sandbox
and generation isolation continue to apply; no production security claim.

Within one layout build, nodes with identical computed properties share the
property map and font metrics. Text transformation still resolves node language
separately. Text measurement caches use the exact text, font size, shaping
features and direction. Reused measurements count toward the same shaping input
and glyph budgets. The 1,800-row fixtures check repeated styles with a visible
point click and distinct widths with final-row geometry. A separate 2,400-width
fixture checks the 16 MiB style budget and verifies that the same session still
answers DOM queries after rejection. The budget is measured in bytes, so the
row count at rejection can change with the style representation.

Owned evidence is reproducible through validation-commands.json: nine Rust tests
include 1,000 deterministic malformed flows, 60 same-font/same-viewport layout
cases, 14 Chrome geometry API cases, 37 native authority/cache/quota/recovery checks,
29 decoder adversarial cases and the actual AI/OS preview. This is not sustained
fuzz, complete WPT or a renderer audit. Fifty-nine layout cases share exact golden
contracts with Chrome at a 0.032 CSS-pixel numeric tolerance. A multiple-empty-br
case declares Chrome159's last-rectangle bounding output separately from the
native first-rectangle output prescribed by CSSOM View's all-empty step; fragment
rectangles agree. Both full outputs and the note remain in the corpus/report.

One new direct third-party package is unicode-linebreak0.1.5. Gzip/base64 reuse
already-locked broker dependencies. Exact lock checksums and full notices are in
build/layout-dependencies.json and licenses/layout; verify_layout.py checks them
under normal and optimized Python. The original research interpreter is preserved.

The new cold/warm geometry benchmark uses an empty fixed-width physical box, so
it does not confound viewport/font configuration. Native AI fill/click precedes
warm geometry extraction. All outputs must match before any timing/CPU/RSS/
throughput comparison. SVG/font rendering has no configured equivalent Obscura
performance contract yet. See the current benchmark reports for actual results.

Checkpoint0.26 adds original native flex formatting, anonymous items, flexible
length freezing and first/last baseline propagation. See [FLEX.md](FLEX.md) for
current supported values, owned oracle counts and remaining reference differences.
Earlier component descriptions retain their milestone scope; flex is now a
supported bounded subset. Grid and tables also have native subsets, with full layout and paint coverage still open.

## Replaced raster subset0.27

Decoded native PNG/JPEG/GIF/WebP first-frame intrinsic dimensions now participate
in block/inline/atomic/flex layout. The native image width/height getter uses the
content box and rounds to integer CSS pixels; detached/non-rendered dimensions
use attribute hints then natural dimensions. See [images](IMAGES.md) for37 owned
Chrome cases,52 policy/quota/lifecycle probes, export limits and unsupported work.

Checkpoint0.29 adds [root/nested native scroll and view projection](SCROLL.md).
Normal-flow scrollports establish formatting contexts; document geometry stays
in layout and is projected to client coordinates together with ancestor clips.
PNG uses this view. Passive SVG still rejects nonzero scrolling and clipping.

Checkpoint0.30 adds replaced inline SVG root boxes and typed native child/instance
geometry/hits/paint, plus bounded fractional HTML/SVG opacity layers. The passive
SVG exporter retains its own limitations and rejects embedded native SVG scenes.
See [VECTORS.md](VECTORS.md) for current supported shapes, sizing, CSS and guards.

Checkpoint0.32 adds native form value/state layout/paint, masked passwords,
clipped widget text and pointer focus/Space defaults. See [WIDGETS.md](WIDGETS.md)
for theme/configuration differences, bounds and still unsupported UI. This does
not complete widget/input/paint/platform/security or the full browser goal.
