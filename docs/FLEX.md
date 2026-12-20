# Original Rust flex formatting: checkpoint0.26

`rook-layout` now formats flex/inline-flex containers through native DOM/CSS and
the existing pinned fonts. It does not embed another browser/layout engine.
This extends the normal-flow/atomic engine in [LAYOUT.md](LAYOUT.md).

Native CSS adds12 longhands (72 total) and flex/flex-flow/gap shorthands (10 total).
Values, CSS-wide keywords, variables/pending state, priorities, serialization and
computed lengths use the original CSS tokenizer/cascade. Direct flex items undergo
computed blockification, while the source DOM/order/ref identities remain intact.
Property syntax support does not assert that every used layout value is supported.

The layout pipeline collects order-modified items, including anonymous text items,
computes real-font min/preferred contributions, collects flex lines, then resolves
flexible lengths with min/max violation freezing. It supports row/column/reverse,
wrap/wrap-reverse, grow/scaled shrink (including factors below1), used automatic
minimums, definite percentage bases, physical padding/margins, gaps, main/cross auto
margins, justify/align packing, stretch/reflow and first-baseline alignment. Normal
blocks propagate first/last line baselines; inline-flex uses the first baseline.
Intrinsic and used sizes remain native, lazy and revision/viewport scoped.

The implementation follows the [Flexbox algorithm](https://www.w3.org/TR/css-flexbox-1/#layout-algorithm)
and [box-alignment gap model](https://drafts.csswg.org/css-align-3/#gap-flex), checked
against installed Chrome with exactly the same pinned fonts and viewport. It is
not a complete flex/WPT implementation. Full flex intrinsic/fractional/percentage
rules, orthogonal writing modes, last/content baseline groups, collapsed items,
out-of-flow/contents/table/replaced widgets and complete paint stacking/clipping
remain open. Unsupported used formatting modes raise NotSupportedError. General
vertical-align, grid/tables/images/native raster/window/security gates remain open.

One new declared reference difference preserves both complete outputs: with a
padded border-box item and zero flex basis, the native implementation uses the
unfloored inner base specified in Flexbox9.2. The owned1:2 case yields outer widths
100/200; installed Chrome159 yields106.671875/193.328125. This is an explicit
remaining reference discrepancy, not a conformance/performance win. The prior
all-empty-br bounding difference also remains. All other recorded shared geometry
contracts must match within0.032 CSS pixels; raw values/notes remain in the corpus.

126 layout cases (124 shared),54 CSSOM cases (52 shared),43 native geometry/cache/
quota/authority checks,14 geometry API cases and the actual AI/SVG/OS preview are
in the current validation manifest. Five native flex tests cover growth/shrink
freezing, wrapping/reverse/order identity, automatic minimums, stretched descendant
percentages and500 deterministic malformed flex scenes. Existing1,000 malformed
normal flows and the100-level intrinsic cache check are retained. These are smoke
and owned differential checks, not sustained fuzz or an independent audit.

No new dependency, unsafe code, IO authority or worker permission is added. Flex
lines join the4096 line budget; solver/item visits join the4M work budget and must
freeze at least one item per iteration. Existing glyph/fragment/shaping/style/scene
budgets and native broker deadlines still apply. Intermediate allocations and
hard native/RSS/CPU/ArrayBuffer limits are not established.

The visible demo now uses actual flex rows/columns and a native AI button action.
SVG contains real native box/glyph paths; its PNG is macOS review rasterization,
not a native PNG/window/full CSS painter. Nonoverlapping static backgrounds work;
full order-modified stacking/paint interactions remain open.

The added cold/warm flex task uses fixed physical empty boxes and exact before/
after rectangles, independent of font configuration. Native AI fill/click precedes
warm extraction. All output/capture/accounting gates must pass before timing,
CPU, sampled full-tree RSS or serial throughput can be compared with pinned
Obscura v0.2.9. SVG performance is a separate, unestablished contract. Goal active.
