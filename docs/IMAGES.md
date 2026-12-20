# Native raster images: checkpoint0.27

Rook loads PNG, JPEG, GIF and WebP bytes through the existing Rust network broker
and decodes their first frame in the sandboxed worker. Browser parsing, resource
state, replaced-element layout and AI authority remain original Rust. The decoder
is the pinned Rust `image`0.25.10 crate with only four format features enabled;
V8 still executes JavaScript. This is a bounded image subset, not full HTML image
or CSS image conformance.

`HTMLImageElement`/`new Image(width,height)` expose `src`, `crossOrigin`, `alt`,
`complete`, `currentSrc`, `naturalWidth/Height`, rendered `width/height`,
`decode()` and load/error events. Successful completion invalidates the native
layout cache and AI references through the document revision. Old source-version
replies cannot replace newer pixels. New documents/sessions have fresh state.
Detached images can load; images inside template content remain inert until moved
out. The task queue drains image events and decode microtasks before window load.
Full HTML request switching, microtask timing and WebIDL remain incomplete.

A typed `image` request uses tokens 49..80, separate from scripts 1..16 and stylesheets 17..48.
The broker owns the document origin and validates exact grants, URL/DNS/IP, TLS,
redirects, mixed content and CORS/CORP before delivering binary bytes in an image
payload. Script/stylesheet receivers reject that payload, and image delivery
rejects text-source payloads. MIME must be PNG/JPEG/GIF/WebP and match the signature.
No ambient cookies, files or image-triggered script authority are granted.
Image loads under an enforced CSP still use the conservative denial policy.
Full `img-src` handling remains open.
Late policy revokes native state; an already executing bounded broker request can
finish, while its obsolete result is ignored.

| Bound | Value |
| --- | --- |
| Encoded bytes per image | 192 KiB |
| Width / height | Each at most4096 |
| Pixel count | At most2,097,152 |
| Decoder allocation limit | 16 MiB best effort |
| Document resource requests / source versions | 32 /128 |
| Document encoded delivery / successful lifetime RGBA | 2 MiB /32 MiB |
| Image discovery work / decode promises | 4 million visits /128 |
| Normalized PNG output | 192 KiB per bitmap, optional when too large |

Dimensions, pixel count and remaining document RGBA budget are checked before
producing decoded pixels. Codec intermediate allocations are covered by upstream
[best-effort limits](https://docs.rs/image/0.25.10/image/struct.Limits.html), not a hard native RSS or CPU cap. Failed image fetch/decode
normally emits error and keeps the document usable; discovery/request/version
budget violations invalidate the operation. Pixels are held in immutable shared
native storage; releasing an old bitmap does not refund lifetime decode credits.

Native block/inline/flex image boxes use decoded intrinsic dimensions, width and
height hints, CSS dimensions, padding, min/max constraints and aspect-ratio sizing.
The owned Chrome oracle records37 cases using the same original fixtures.
The native renderer exports decoded pixels as metadata-free RGBA8 PNG data URIs
inside its bounded SVG. The client allows only this exact passive image profile:
PNG signature/chunks/CRC, dimensions, RGBA8, no interlace/ancillary chunks, bounded
exact zlib expansion and valid row filters. External image URLs, SVG data URIs,
scripts and arbitrary image formats remain rejected by the preview decoder.
The existing192 KiB raw SVG,44 KiB gzip and64 KiB RPC result bounds still apply;
a successfully decoded large photo may exceed export capacity. SVG rendering then
fails explicitly. Legacy preview.png uses macOS ImageIO through `sips`;
checkpoint0.28 adds independent [native CPU PNG](RASTER.md), with no desktop UI.

Not supported: `srcset`/`picture` selection or density correction, SVG/data/blob/file
image sources, animated playback, EXIF orientation, full ICC/color management,
web fonts, lazy-loading scheduling, complete dimension-attribute parsing,
broken-image/alt paint, object-fit/position, Canvas.drawImage/pixel readback and full replaced/flex/paint ordering. Native pixel export is a trusted controller operation; future page Canvas image APIs need native origin-clean/redirect-taint tracking.
The 52 owned isolation probes and malformed-byte smoke tests are regression
evidence, not sustained fuzzing, WPT coverage or an independent security audit.

Run `python3 examples/images.py artifacts/rook` for HTTP -> native AI click ->
`decode()` -> trusted PNG-in-SVG. `scripts/check_images.py` compares real HTTP
images/DOM/layout with isolated Chrome; `scripts/check_image_isolation.py` checks
actual broker/policy/quota/realm/ref behavior. Dependency and fixture pins plus
53 full upstream notices are verified offline by `scripts/verify_images.py --check`.
Original checker fixtures can be regenerated using the `rook-image` Rust example
`fixtures`; no third-party photo or artwork is included.

The cold `image-intrinsic-geometry` and warm `native-raster-decode` profiles require
real decoded dimensions. Warm HTTP captures retain every per-navigation asset
request, including an unsupported engine's incomplete graph. A failed natural-size
check disqualifies that profile from latency/CPU/RAM/throughput comparisons.

Checkpoint0.28 adds [direct native CPU PNG](RASTER.md) from decoded RGBA, independent
of the optional192 KiB per-image normalized PNG and SVG transport. Original alpha
PNG and deterministic high-entropy JPEG stress fixtures supplement the checker
corpus. Native photo capture can exceed64 KiB through frame chunks; responsive,
animated, full color/EXIF and wider image semantics remain open.

Native inline SVG DOM paint is a separate typed scene in [VECTORS.md](VECTORS.md).
Regular HTML image loads retain their raster MIME policy. The
[CSS mask image path](CSS.md#external-image-masks) has a separate broker credit and
passive external SVG decoder.

Checkpoint0.32 adds native form value/state layout/paint, masked passwords,
clipped widget text and pointer focus/Space defaults. See [WIDGETS.md](WIDGETS.md)
for theme/configuration differences, bounds and still unsupported UI. This does
not complete widget/input/paint/platform/security or the full browser goal.
