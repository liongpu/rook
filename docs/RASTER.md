# Native Rust PNG paint: checkpoint0.32

Rook paints its own native layout scene into a CPU pixmap using tiny-skia0.12.0
with only std/SIMD features. Original Rust code selects CSS paint phases, native
boxes, decoded RGBA and typed contours from the pinned Noto fonts. It encodes the
frame with the existing pinned Rust PNG codec. This path calls neither an SVG-string renderer nor
macOS ImageIO. The SVG exporter and its OS review PNG remain separate artifacts.

The painter handles a bounded static block/inline/atomic/flex subset: propagated
canvas background, block backgrounds, inline foreground, atomic contexts and
order-modified flex item traversal. Images use straight-to-premultiplied RGBA
conversion and bilinear sampling; glyphs use native unhinted contour paths.
Captures are opaque over white. Native root/nested scroll, rectangular clips,
inline SVG with local linear gradients, clip paths and alpha/luminance masks,
HTML list markers, and fractional HTML/SVG group opacity are supported subsets. General positioning,
rounded and complex HTML clipping, general borders/full widgets, decorations and
full CSS paint remain open.
Unsupported modes recognized by the layout/painter fail explicitly. CSS syntax
support and declarations that the CSS subset ignores do not prove paint support.

The CPU backend has eight dependency pins and thirteen full upstream notice files
under licenses/raster; `scripts/verify_raster.py --check` verifies them offline,
including under Python -O. PNG encoding reuses the image dependency closure; no
extra SVG parser, system font loader, OS renderer or browser engine is introduced.
Upstream [tiny-skia](https://docs.rs/tiny-skia/0.12.0/tiny_skia/) is a raster backend,
not a complete browser layout/paint implementation.

The trusted NDJSON/MCP controller APIs are:

| Tool | Parameters | Result |
| --- | --- | --- |
| rook_render_png | session | PNG metadata: opaque frame, width, height, bytes, revision, chunk_bytes |
| rook_read_png | session, frame, offset, length1..32768 | Validated bounded base64 chunk and captured metadata |
| rook_click_at | session, frame, x, y | Native hit/activation result and fresh semantic snapshot |

Every capture replaces the previous frame. Handles bind to the broker's random
run/session namespace and capture publication epoch, then map to a private native
frame ID. Navigation and session close revoke them. Reads return the immutable
captured PNG even after DOM changes, labeled with the captured revision and
viewport. Pixel activation additionally requires the current document revision,
finite in-frame coordinates and native hit/action availability. A changed DOM or
viewport rejects activation before dispatch. This allows atomic chunk assembly
without allowing stale coordinates to activate a changed page.

An attached iframe contributes a sandboxed child PNG to the parent's native
paint order. A native point hit over its content box routes to the child only
while both captures remain current. [Iframe composition and input](IFRAME-SESSIONS.md#parent-png-and-point-input).

Each retained PNG occupies a native worker frame buffer. Composition keeps
public captures and temporary child exports separate. The broker validates metadata/chunks, scope, range and base64
size. The client helper validates the complete normalized PNG signature, chunk
framing/CRC, RGBA8/noninterlaced format, bounded exact zlib expansion, row filters,
dimensions and metadata before a caller saves or displays the image. Existing
64 KiB ordinary result and512 KiB transport bounds remain intact. A large photo
can therefore paint directly from RGBA even when its normalized per-image PNG or
SVG exceeds the older export limits.

| Own accounting bound | Value |
| --- | --- |
| Frame dimensions / pixels | Each1..16384 / at most4,194,304 |
| Primary RGBA canvas | At most16 MiB |
| Encoded frame | At most16 MiB +64 KiB |
| Capture count / viewport pixels per document | 128 /128 Mi pixels |
| Estimated clipped primitive/image pixel work per capture | 64 Mi |
| Glyph cache / contour accounting per capture | 2048 /4 MiB |
| Native PNG chunk | At most32 KiB before base64 |
| Read requests / delivered bytes per document | 16384 /512 MiB |

Limits are independent, nonrefundable lifetime credits for this prototype. Codec,
path/raster/encoder intermediates, allocator retention, native CPU/RSS and long
sessions still need stronger production controls. The existing watchdog/broker
operation deadlines are additional boundaries, not a hard per-primitive CPU cap.

Point activation delivers a private-state MouseEvent with client coordinates,
initial native target offsets, view/detail/button state and isTrusted=false.
Page geometry, query, JSON and constructor overrides cannot choose the native hit
target or screenshot pixels. Public MouseEvent constructors/getters are a subset.
Pointer/mousedown/up/move/drag/wheel, full focus/gesture/Screen/scroll/WebIDL behavior
remain required. There is no trusted user gesture or page Canvas pixel readback.
Future Canvas image APIs need native origin-clean/redirect-taint tracking.

Owned checks include actual PNG pixels against isolated same-font Chrome, explicit
RGB/image/glyph tolerances, frame/chunk/session/revision/point/quota probes,
malformed PNG/chunk peers and HTTP -> PNG -> native point click -> PNG preview.
Glyph coverage/bounds comparisons do not claim exact font raster equality.
The row-reverse overlap case retains different complete pixel expectations: Rook
keeps order-modified DOM paint traversal; installed Chrome159 paints/hits red A
above blue B despite both order0 and the same A x30/B x0 geometry. This is recorded
as a reference difference, with both images retained. It is excluded from shared
parity and performance claims. The [flex specification](https://www.w3.org/TR/css-flexbox-1/#flex-direction-property)
states that reverse flow does not reverse painting order; no independent WPT or
browser-bug conclusion is inferred from this one owned case.

`python3 examples/render_png.py artifacts/rook` runs the actual native pipeline and
saves reports/latest/native-preview.png. `scripts/png_capture.py` is the bounded
client assembly helper. `scripts/benchmark_raster.py` measures Rook's full capture,
chunk read and validation workflow with separate timing/CPU, memory and serial
throughput tracks. It makes no comparative renderer claim against the pinned
Obscura no-render binary. Existing common Obscura cold/warm profiles remain the
comparison for semantic browser work. Desktop UI, wider real-site compatibility,
WPT/fuzz/audit, hard quotas, V8 heap sandbox, signing/updates and production gates
remain open; the full goal stays active.

Checkpoint0.29 adds [native view scrolling and rectangular clips](SCROLL.md),
including original image/glyph/background projection and private camera epochs.
Rounded/general clips, full scroll directions/interaction and broader paint remain
open. Checkpoint0.30 adds [typed SVG paths and bounded opacity layers](VECTORS.md);
live layer depth8/32MiB and layer work charges supplement the existing bounds.

Checkpoint0.32 adds [native form display](WIDGETS.md), clipped immutable text,
masked passwords and point focus/Space defaults. Theme pixels differ from OS
controls. Existing capture cost profiles remain separate from widget-specific
performance, which has not yet been benchmarked. Full browser goal stays active.
