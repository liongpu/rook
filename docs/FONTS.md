# Font declarations and computed state

Checkpoint0.24 adds native normal-flow geometry and passive glyph-outline SVG.
See [LAYOUT.md](LAYOUT.md) for the supported subset and remaining full-layout/paint
gates; component milestone descriptions below retain their original scope.

Original Rust code now expands font, font-variant and font-synthesis declarations,
with native cascade/variable/priority/CSSOM state. This is a font value model, not
font loading, system font lookup or rendering. Checkpoint 0.23 adds a separate
[immutable font data/shaping/metrics pipeline](TEXT-METRICS.md); this declaration
model by itself does not perform used-font selection or layout.

## Declaration model

The supported table now has 60 longhands and six shorthands. The font shorthand
sets/resets 19 properties, including variant subproperties, kerning/optical sizing,
size adjustment, language override and feature/variation settings. Omitted values
reset; independent font-synthesis weight/style/small-caps and font-palette survive.
Regular syntax supports style/oblique angle, CSS2 small-caps, weight, named stretch,
required size/family and optional line height. Invalid declarations are atomic.
CSS-wide values apply to the whole group. Platform system-font keywords such as
caption/menu are intentionally unsupported, and CSS.supports reports false.

Font variants cover common caps/position/emoji/ligature/numeric/East Asian flags,
normal/none and historical forms. Synthesis supports weight/style/small-caps/none.
Low-level tags require four printable ASCII characters. Font variation numbers
and other numeric literals retain the existing finite/magnitude bounds; advanced
functions, system-font mapping, font-width alias, synthesis-position, alternate
functions, full size-adjust grammar and exact numeric/WebIDL edges remain open.

Specified and computed serialization are distinct. Specified oblique units and
numeric/ligature order survive; computed angles are degrees, stretches percentages,
variant flags canonicalize, and feature/variation tags sort with last duplicate
winning. A font shorthand is not serialized when noninitial reset-only values or
mixed priorities prevent faithful representation. No metric/layout support is
inferred from CSS.supports accepting a declaration.

Variables on a shorthand create native pending subproperties. Longhand overrides
retain that state through lossy style attribute serialization and viewport cache
invalidation. Direct attribute epochs replace it. Existing retained state limits
remain 128 nodes / estimated 256 KiB string bytes, with specific rejection and
fresh-document recovery probes; these are not hard process RSS/CPU caps.

## OpenType features in layout

Native layout passes computed `font-feature-settings`, `font-kerning`,
`font-variant-ligatures`, `font-variant-numeric`, and
`font-variant-east-asian` to the embedded-font shaper. The last explicit setting
for a tag overrides the corresponding higher-level property. Intrinsic widths,
line layout and glyph outlines use the same settings. Font tags unsupported by
the selected face retain that face's default glyphs.

The layout shaper accepts up to 64 distinct settings per resolved style. It
caches resolved settings for one layout pass. Native output still uses the
embedded Noto faces, with font size/character/run/glyph and layout work limits.
Web font loading, synthesized caps, variable axes and platform font resolution
remain open. [CSS font feature precedence](https://www.w3.org/TR/css-fonts-4/#feature-precedence).

## Evidence

The owned 56-case font corpus uses native broker/OS-sandboxed V8 and independent
fresh-profile Chrome. It records 54 shared outputs, a platform-system-font
capability difference and the existing shorthand removeProperty return difference
observed in Chrome159. Unsupported capability cases are not counted as standard
conformance wins. Native probes check ref/revision/cache/session/viewport/epoch
behavior, independent synthesis/palette, atomic rejection, page prototype/JSON
forgery, no implicit font URL IO and retained count/byte budgets/recovery.

The source also fixes the 0.21 MediaQueryList boundary bug: private matching keeps
the raw query while media/events use its CSSOM string. A new viewport regression
checks engine-local agreement with the stylesheet at the close fractional boundary
before/after resize; it does not assert equal cross-engine floating-point precision.

Run python3 examples/fonts.py artifacts/rook for owned HTTP HTML, native AI fill/
click, shorthand cascade/reset and computed metadata assertions. No fonts are
fetched or rendered. The new cold/warm font benchmark uses those same explicit
computed fields; a baseline that returns different fields is a capability diagnostic,
with every comparative metric disabled. Full browser goal remains active.

References: [CSS Fonts](https://drafts.csswg.org/css-fonts-4/#font-prop),
[CSSOM](https://drafts.csswg.org/cssom/#serializing-css-values).
