# Native scrolling and rectangular clipping: checkpoint0.29

Rook keeps document layout coordinates separate from the current view. Rust owns
root/nested scroll offsets, clipped scrollable extents and per-node projections.
DOMRect/getClientRects, elementFromPoint, PNG glyph/image/background paint and
controller point activation consume that same projection. Scrolling reuses the
layout scene; it does not manufacture a DOM mutation or spend a layout rebuild.
DOM/style/viewport changes rebuild layout and clamp offsets to reachable content.
The layout scene retains the overflow, direction and used margins for its boxes.
View projection uses those values while the document revision and viewport match,
so geometry reads and scrolling share the same resolved CSS.

The supported subset has right/down root and block/atomic/flex scrollports, used
padding extents, visible-overflow propagation and rectangular ancestor clips.
Overflow hidden/auto/scroll permits programmatic scrolling; clip does not. Root
and body overflow propagation is handled for the current standards-style HTML
subset. Inline overflow does not create an element scrollport. Native layout uses
no scrollbar gutter or scrollbar UI. Chrome reference fixtures author
scrollbar-width:none to remove its classic gutters; Rook does not yet implement
that property's grammar or scrollbar styling.

The trusted controller tool is `rook_scroll(session,x,y,ref?,relative=false)`.
Omit ref for the current root viewport; a supplied ref must belong to this session,
current snapshot and DOM revision. Absolute coordinates or relative deltas are
finite and bounded to +/-10,000,000 CSS pixels per request. Rust clamps them to
reachable content and returns native left/top, scroll width/height and client
width/height plus a fresh semantic snapshot. Page scroll/geometry/JSON overrides
cannot select the native state or the hit target. MCP now exposes20 tools.

Public DOM APIs include Window.scroll/scrollTo/scrollBy, scrollX/Y and page offsets,
Element.scroll/scrollTo/scrollBy and scrollTop/Left, scrollWidth/Height and
clientWidth/Height/Top/Left, and Document.scrollingElement for this HTML subset.
At1dppx, requested offsets are rounded to device pixels. Dictionary/numeric
conversion, nonfinite normalization and clamping are owned regression profiles.
The current [CSSOM View editor's draft](https://drafts.csswg.org/cssom-view/) and
installed Chrome159 return Promise<ScrollResult>; instant operations resolve with
interrupted:false after the native completion task. Invalid method arguments
reject promises; attribute getters/setters retain synchronous errors. Coalesced
root scroll events target Document and bubble; element scroll events do not.
These generated events remain untrusted in Rook. No browser event-timing, smooth
animation/interruption, scrollend or full WebIDL parity is claimed. Native state
follows the [overflow distinctions](https://www.w3.org/TR/css-overflow-3/#overflow-properties),
with explicit unsupported directional origins and paint modes.

Every effective camera/scrollport change increments a private native view epoch.
PNG captures keep that epoch together with the captured DOM revision. Old chunks
remain readable immutable snapshots; activation additionally requires the current
view epoch. A same-position no-op does not invalidate activation. New capture,
navigation and session close still revoke the old public handle. The opaque frame
identifies its immutable camera; its public revision continues to describe DOM
state. A scroll handler that mutates DOM also invalidates activation normally.

| Own accounting | Limit per document/capture |
| --- | --- |
| Native scroll changes | 4096/document |
| Native lifetime targets / queued event targets | 512/document |
| Retained nonzero offsets | 512/document |
| Public scroll promises created / pending | 4096/document /128 at once |
| View traversal nodes / retained accounting | 32768/build /16 MiB |
| One reusable rectangular clip mask | At most4 MiB/capture |
| Mask clear/rebuild | Charged to existing64 Mi pixel-work/capture credit |

Existing geometry4096 reads/layout128 rebuilds, glyph/image/frame/chunk limits and
operation watchdogs remain. Intermediates, allocator retention, native CPU/RSS and
production long sessions need stronger controls. A limit is not an independent
security audit or a hard CPU/RSS cap.

Owned references cover root/element APIs, actual clipped empty-box pixels, cached
scene reuse across140 controller scrolls, session/ref isolation, same-DOM camera
staleness, immutable reads, native point activation, page prototype overrides,
content shrink, coalesced events, bounded promises and an awaited scroll chain
that reaches an actual owned HTTP endpoint while the controller sends no next RPC.
Pending scroll completions wake the idle worker through its existing task path. Font/image clip cases use
the existing five pinned fonts and original RGBA assets in the raster oracle.
`examples/scroll.py artifacts/rook` performs owned HTTP -> root/nested AI scroll ->
PNG -> point click -> PNG and retains scroll-preview.png. Raster benchmark's third
profile measures two native AI scroll requests plus capture/read/PNG validation,
alternating two verified camera outputs. It is Rook-only, with no comparative
render win against the pinned Obscura no-render configuration.

The public HTTPS Example Domain smoke now requires actual native PNG and bottom
scroll output. Checkpoint0.30 adds typed inline SVG and atomic opacity layers;
[VECTORS.md](VECTORS.md) describes the subset and its limits. The observed DOM,
source digest and pixels are retained, without a whole-page fidelity claim.
Optional record-capability mode remains diagnostic only. Navigation/Fetch/module
gates remain independent, and the full browser goal remains active.

Still required: smooth/wheel/keyboard/gesture scrolling, scrollIntoView, negative
RTL/reverse origins, scroll anchoring/snap/chaining, scrollbar layout/UI/styling,
VisualViewport, full quirks/body propagation, rounded/complex clips, positioned
paint, full SVG/opacity/images/fonts/CSS/platform behavior. Passive SVG export
explicitly rejects nonzero scroll projection; use native PNG for the supported
view. Desktop, broad real-site compatibility, WPT/fuzz/audit, hard isolation,
updates and production gates remain open. The full browser goal stays active.
