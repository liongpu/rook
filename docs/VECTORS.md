# Native inline SVG and opacity: checkpoint0.30

Rook builds a typed immutable SVG scene directly from its Rust DOM and CSS.
Original Rust numeric/path/transform code supplies tiny-skia paths; native fill,
expanded stroke outlines and opacity layers paint into the existing CPU PNG.
No SVG string is handed to a renderer, no XML/OS rasterizer is called, and the
vector builder has no filesystem/network authority. Dependencies are unchanged.
External SVG images remain blocked by the image MIME policy.

The supported static subset is rect, circle, ellipse, line, polyline, polygon,
path, g and local same-root use. Paths include relative/repeated commands,
smooth cubic/quadratic curves and elliptical arcs converted to cubic pieces.
Group/child affine transforms, viewBox, preserveAspectRatio meet/slice/none and
alignment are supported. The root SVG is an HTML replaced box: intrinsic ratio
is separate from default object dimensions, CSS sizing applies, and its content
viewport clips descendants by default. Native scroll projection also applies.

SVG paint properties include fill, stroke and their opacity and winding controls,
pointer-events, clip-path, clip-rule, mask, mask-type, stop-color and stop-opacity.
Presentation attributes
join the native cascade before author rules at specificity0; inline styles,
important, variables and inherited currentColor use the same native machinery.
Local use expansion computes styles with a virtual parent without poisoning the
source DOM's computed-style cache. This is a bounded shadow-style subset, not
complete SVG use/CSS selector or specialized SVG DOM conformance.

SVG style elements and their imports use the existing typed CSS broker, policy,
generation and source budgets. Full SVG stylesheet parser-blocking/lifecycle
semantics have not been established. Local use cannot fetch an external resource.
Shapes have precise fill-rule/stroke hit masks, not just bounding-box hits.
Transparent paint remains hittable; pointer-events controls hit eligibility.
Use hits retarget to the instance owner. Native shape mutation invalidates layout,
pixels and frame activation through the existing document revision. Immutable
old frame reads and current-coordinate activation remain distinct authorities.

## Local gradients, clip paths and masks

Linear gradients can paint fills and strokes. They support local `href` chains,
color stops, both coordinate systems, affine gradient transforms and the three
spread modes. Clip paths combine their filled outlines, including even-odd
holes, for paint and point targets. Masks composite their alpha or sRGB
luminance inside the mask region. Geometry in a masked-out region remains
eligible for hit testing. References resolve inside the current SVG root and
issue no network requests. [SVG paint servers](https://www.w3.org/TR/SVG2/pservers.html),
[CSS Masking](https://www.w3.org/TR/css-masking-1/).

Dashed strokes use the same user-space outline for painting and point hits.
The cascade accepts inherited dash patterns and offsets, SVG user units, supported
CSS lengths and viewport-diagonal percentages. Odd patterns repeat and an all-zero
pattern paints as a solid stroke. The scene bounds expansion with the control-polygon
length before calling the stroker. Authored `pathLength` calibration remains open.
[SVG stroke dashing](https://www.w3.org/TR/SVG2/painting.html#StrokeDashing).

The fixture `benchmarks/fixtures/svg-paint.html` checks 16 interior RGBA samples
and 13 hit targets against Chrome and Firefox, including painted dashes and gaps.
It exercises a clipped shape's
native point click through MCP. The samples use a three-level channel tolerance
for interpolated colors. Group object-bounding-box coordinates can be conservative
for transformed curves. Radial gradients, patterns, compound CSS mask layers,
clipped clip-path sources and HTML clipping and masking remain unsupported.

HTML and SVG fractional opacity composite a whole group once, including overlaps.
HTML opacity contexts paint and hit after ordinary flow at stacking level0;
nested groups remain atomic. The propagated canvas background is inside root
HTML opacity, while body opacity does not wrap the propagated canvas. General
positioned stacking/z-index and complete CSS painting order remain unsupported.

| Own accounting bound | Value |
| --- | --- |
| Source nodes per SVG root | 512 |
| Expanded visits / depth / resource reference depth | 1024 /32 /16 |
| Stops per linear gradient | 64 |
| Dash values per authored pattern / estimated interval visits per SVG root | 64 /8192 |
| Processed path source / total path segments | 64KiB /8192 |
| Retained vector scene accounting | 4MiB |
| Absolute numeric input / transformed geometry tight bounds | 1,000,000 /10,000,000 |
| Stroke width / expanded segments per stroke | 4096 /32768 |
| Transform functions per attribute | 32 |
| Live layer depth / auxiliary RGBA and A8 bytes | 8 /32MiB |

Layer clear/composite and clipped shape work consume the existing64Mi pixel-work
credit. Primary4MP canvas, glyph/frame/read/document quotas remain independent.
Intermediate stroke/path/raster allocations and query work are not hard native
CPU/RSS/allocator caps. Seeded malformed parser unit tests are smoke tests, not
sustained fuzzing. Audit, WPT, hard isolation and production gates remain open.

Explicit unsupported modes include root SVG transforms, nested SVG viewports,
symbol, SVG text/images, foreignObject, rounded rectangles, external resources,
radial gradients, patterns, filters, markers, dash length calibration and non-scaling
strokes. CSS syntax accepted/ignored elsewhere is not a paint-support guarantee.
Passive SVG export rejects embedded native vector scenes; use native PNG.

Owned pixel cases live in benchmarks/raster.json; vector-api.json compares actual
CSS/DOMRect/precise hit outputs with fresh isolated Chrome contexts.
check_vector_isolation.py exercises real frames, mutations, use/disabled/inert
actions, typed HTTP CSS/CSP, no-IO rejections, quotas and fresh-document recovery.
`python3 examples/vectors.py artifacts/rook` opens an owned HTTP fixture, paints,
clicks a native SVG shape and retains reports/latest/vector-preview.png.

The public Example Domain smoke requires actual HTTPS -> native PNG -> bottom
scroll -> PNG. It records observed DOM/source/pixels; it does not establish whole
page pixel fidelity, multilingual coverage or arbitrary-site compatibility.
The fourth native PNG benchmark profile validates the owned vector fixture's
independent golden digest and action before measuring capture/read/validation.
It is Rook-only: Obscura's pinned no-render output has no equivalent screenshot
task. Common semantic cold/warm benchmarks remain the comparative workloads.
The full browser goal stays active.
