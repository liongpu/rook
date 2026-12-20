# Pinned font data and Rust text measurement: checkpoint 0.23

Checkpoint0.24 adds native normal-flow geometry and passive glyph-outline SVG.
See [LAYOUT.md](LAYOUT.md) for the supported subset and remaining full-layout/paint
gates; component milestone descriptions below retain their original scope.

Rook now measures real glyphs through the OS-sandboxed V8 worker. The new
rook-font crate owns bounded text/run assembly and geometry. rustybuzz 0.20.1
provides OpenType shaping, ttf-parser 0.25.1 parses the immutable font tables,
unicode-bidi 0.3.18 resolves bidi runs, and unicode-script 0.5.9 supplies scripts.
This is the foundation for inline layout. No pixels, page geometry or window
are produced by this checkpoint.

## Data and authority

Five unmodified TTF files are embedded with include_bytes: Noto Sans regular,
bold, italic, bolditalic, and Noto Sans Arabic regular. The TTF data totals
2,493,472 bytes. build/fonts.json pins source commit, URL, length and SHA-256;
crates/rook-font/data/OFL.txt preserves the full OFL-1.1 notice. Eight new
external dependencies and full upstream notices are pinned in
build/font-dependencies.json and licenses/fonts. The offline build gate
scripts/verify_fonts.py checks these exact data/lockfile/notice inputs.

No runtime font file access, installed-font discovery, font URL loading,
FontFaceSet or @font-face execution is introduced. Unknown families and generic
families currently fall back to bundled Noto Sans; Noto Sans Arabic can be
selected explicitly and supplies Arabic glyph fallback. Latin weights choose
400 or 700 and italic selects an actual italic face. Arabic has only a regular
face. Full family fallback, synthetic styles, small caps, stretch, variable/color
fonts, CJK/emoji and comprehensive Unicode/script/font matching remain open.

Each document has fresh native context state. Only immutable parsed font tables
are shared within a worker process. There is no text-dependent global cache or
OS font fingerprinting. The browser broker still has sole network authority.
The new core forbids unsafe Rust. This does not prove the whole dependency tree
or V8 safe; existing V8 FFI/heap-sandbox and production audit gates remain.

## Geometry and web bridge

The core normalizes TAB/LF/VT/FF/CR to SPACE (VT is a compatibility extension
to Infra ASCII whitespace), resolves visual bidi runs, segments
by script/font and shapes real OpenType glyphs. Returned native glyphs carry font
and glyph IDs, UTF-8 byte clusters, positions and advances in CSS px. Clusters
are not UTF-16 caret offsets and are not used as control-selection indices.
Missing characters remain .notdef glyphs; no hidden platform fallback occurs.

HTMLCanvasElement.getContext('2d') returns a **measurement-only** context.
Other context types return null. Supported state is font, fontKerning, direction,
textAlign, textBaseline, save/restore/reset and width/height reset semantics.
measureText returns branded readonly width, actualBoundingBoxLeft/Right/Ascent/
Descent and fontBoundingBoxAscent/Descent. No bitmap is allocated. Drawing,
readback, images, transforms, clipping, remaining TextMetrics fields and the full
Canvas/WebIDL surface are absent. Obtaining this context does not mean painting
is supported.

Font syntax reuses the native CSS declaration parser. Supported lengths are
resolved at assignment against native computed canvas/root font size and virtual
viewport. Canonical state uses px and omits line-height. Small caps, non-normal
stretch, relative weights, font-size keywords and font-relative ex/ch/cap/ic/lh/
rlh are not implemented and leave the previous canvas font unchanged. Sizes are
limited to (0,4096] CSS px. The native CSS value model has a broader metadata
subset; it does not imply used-font/layout support.

Advances and ink boxes use unhinted outlines. Stable font boxes use the first
available font's hhea metrics rounded to CSS px at the current fixed 1dppx. Em
baselines use the hhea ratio, quantized to 1/64 CSS px; hanging/ideographic use
bounded fallback baselines. A no-ink canvas run retains a degenerate point at
the final glyph origin, without treating spaces as painted outlines. Full BASE
table/platform/high-DPI parity remains open. Inherited direction currently follows
computed CSS direction; full HTML dir/auto directionality and language-sensitive
font shaping remain open.

## Bounds and evidence

Per measurement: 16 KiB UTF-8, 4096 Unicode scalars, 256 shaping runs and 16,384
glyphs checked after shaping. Intermediate shaper allocations are not metered
by that output cap. Per document: 128 lifetime contexts, 4096 native context operations,
1 MiB cumulative measurement input, 32 saved states per context and a 256 KiB
retained-state accounting bound including string/vector capacities and fixed
map overhead estimates. These are application bounds, not hard OS RSS/CPU
quotas. Existing execution deadlines/parent kill-reap/mandatory OS sandbox stay
in force. Quota failures poison the worker; a fresh document recovers.

scripts/check_text_metrics.py loads the exact five pinned TTF responses into a
fresh-profile Chrome through owned HTTP and verifies response hashes/statuses.
It compares 74 owned cases, including Vietnamese NFC/NFD/marks, Latin ligatures,
kerning, Greek/Cyrillic, Arabic/marks/brackets/bidi isolates, mixed directions,
weights/italic, fractional sizes, alignment/baselines/empty spaces, family lists
and relative lengths. Font serialization must agree and all seven numeric
metrics must differ by at most 0.005 CSS px. This is an owned numeric corpus,
not full font/Canvas/bidi conformance or pixel equivalence.

scripts/check_canvas_isolation.py checks real native refs/revision, receiver
brands, state/reset/session/reentrancy/no-IO/quotas/recovery. Four core Rust tests
include a deterministic 2000-input malformed-Unicode smoke; this is not sustained
fuzzing. examples/text_metrics.py demonstrates HTTP navigation and native AI
fill/click followed by width extraction. Public HTTPS smoke measures the real
Example Domain paragraph with the bundled fallback; no site font download or
Chrome whole-page comparison is claimed.

No new font performance comparison with Obscura is claimed: its ability to use
these same font bytes and output contract has not been established. The existing
cold/warm equal-output workloads are rerun for regression accounting. Full goal
remains active; next are used-font integration, block/inline layout and paint.

References: [HTML canvas text metrics](https://html.spec.whatwg.org/multipage/canvas.html#textmetrics),
[rustybuzz source](https://github.com/harfbuzz/rustybuzz),
[pinned Noto source](https://github.com/notofonts/noto-fonts/tree/ffebf8c1ee449e544955a7e813c54f9b73848eac).
