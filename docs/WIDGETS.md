# Native form paint: checkpoint0.32

Rust layout now consumes current native DOM values for input, textarea and closed
single select. The scene stores immutable widget state and bounded shaped text,
not page-owned getters or synthetic HTML. Passwords are replaced with bullet text
before entering retained text/glyph runs. Same-length password pixel equality and
native scene checks exercise that boundary; this is not cryptographic erasure.

The Rook auto theme has native frames, focus/disabled colors, checkmarks/radio and
closed-select indicators. CSS appearance:none suppresses this decoration. Theme
pixels/intrinsic dimensions are Rook policy, not an OS/Chrome appearance clone.
Authored same-configuration geometry and appearance-none/resize:none pixel references are
separate evidence. The CSS inventory becomes83 longhands/ten shorthands.

Text is clipped to each control content viewport through the existing bounded
mask/pixel-work mechanism. Values above4096 UTF-16 units, text above16KiB/4096
scalars and size/cols/rows above1000 fail explicit widget budgets. Existing layout,
font, PNG, frame, read and lifetime limits remain independent. Intermediate
allocations and hard CPU/RSS isolation still require production work.

Native pointer activation can focus a control before its click handler. Current
keyboard input then uses native focus; Space activates checkbox/radio through the
existing cancellable activation/rollback and input/change path. Ref/frame revision
checks remain in force. This does not establish a full mouse down/up/focus sequence
or click-to-caret placement.

Still open: caret/selection painting, internal editor scroll/selection geometry,
full bidi editing presentation, popup/listbox/resize UI, specialized date/time/range/
color/file controls, borders/rounded themes, full UA intrinsic sizing and font
matching, OS/platform appearance and accessibility integration. Unsupported
specialized widgets/listboxes fail explicitly. Passive SVG export rejects native
widget scenes. No new dependency or OS raster service is added.

`python3 examples/widget_form.py artifacts/rook` exercises owned HTTP -> native
PNG -> point focus -> keyboard -> actual form POST and retains widget-preview.png.
Actual gate/benchmark status is recorded in validation.json. Existing common
semantic Obscura and four native PNG profiles do not establish widget-specific
performance or a comparative widget-render win. The full browser goal stays active.

Checkpoint 0.33 adds current native label/control association and cancellable
semantic/point activation with native focus and interactive-descendant guards.
See [LABELS.md](LABELS.md) for actual reference/authority scope and missing APIs.
This does not complete web compatibility, accessibility, production isolation or
the full browser goal.
