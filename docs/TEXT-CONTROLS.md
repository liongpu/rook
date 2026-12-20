# Native text controls: checkpoint 0.14

Rook stores text-control values as bounded UTF-16 in Rust. The V8 value getter,
setter and setRangeText replacement use direct two-byte strings, preserving
surrogate pairs and isolated halves. Other DOM strings still have the existing
UTF-8 limitations; this is not full DOMString/WebIDL support.

## AI operations

| Native method / MCP tool | Contract |
| --- | --- |
| type_text / rook_type_text | session/ref/text; focus an editable text control, then keydown/beforeinput/input/keyup for each Unicode scalar |
| select_text / rook_select_text | session/ref/start/end; optional direction none/forward/backward; focus and set a UTF-16 range |
| press_key / rook_press_key | also accepts a printable scalar, Backspace/Delete and caret Left/Right/Home/End, besides the existing control keys |

Use the latest snapshot refs. Rust checks native namespace/type, connection,
disabled/hidden/inert/fieldset state, readonly and selection support. Focus or
selection changed during idle advances revision and rejects old refs. Native
eligibility is rechecked after focus, keydown and beforeinput handlers. A focus
redirect does not grant a different control a default edit. Navigation intent
stops the remaining typed string; the broker follows it with the normal
URL/DNS/IP/TLS/redirect/SSRF policy and fresh realm.

Supported editing types: HTML text/search/url/tel/password and textarea; invalid
input types use the text default. Email/numeric/date/other specialized input
models remain pending. Programmatic selection can operate on readonly/detached
controls; AI actions require an available native target. Readonly key presses
still emit beforeinput intent, but Rust blocks mutation. type_text itself requires
an editable target before execution.

Text controls expose selectionStart/End/Direction, setSelectionRange, select,
setRangeText with all four selection modes, defaultValue and readOnly, on
HTMLInputElement/HTMLTextAreaElement wrappers. Offsets are unsigned code-unit
positions, clamped natively; reversed ranges collapse to the end. Programmatic
selection queues select tasks; selectionchange is coalesced per control. No
input event is emitted by programmatic value/range APIs. User edits commit change
on blur if the value differs from the focus baseline, before blur/focusout.
The focus baseline is one bounded transient UTF-16 copy per document.

Keyboard insertion dispatches cancelable beforeinput and noncancelable input
through private InputEvent slots. Preventing keydown/beforeinput prevents the
default edit. Handlers may adjust the value/selection; Rust recomputes from current
native state before committing. Textarea Enter inserts LF. Single-line CR/LF are
removed, textarea newlines normalized, URL setter whitespace sanitized. maxlength
blocks an overlong inserted scalar without splitting a new surrogate pair.
Fill retains its legacy whole-value replacement plus input/change contract.

Forward delete/caret boundaries use pinned unicode-segmentation 1.13.3 (Unicode
17). Original Rust backward-delete rules peel a scalar for combining/Indic/Hangul
text while recognizing emoji ZWJ/modifier/keycap, variation-selector, RI and tag
sequences. Unicode 17 Emoji/ModifierBase/Mark ranges are generated from retained,
size/SHA-256-pinned source data; lookup tables are static, not parsed at runtime.
The build verifies source/table/notice integrity with explicit checks under
Python -O. Notices are listed in THIRD_PARTY_NOTICES.md.

## Bounds, privacy and remaining behavior

type_text accepts 4096 UTF-8 bytes and 1024 scalars per call; CR/LF map to Enter,
other control characters are rejected. Text values cap at 65,536 UTF-16 units.
Persistent UTF-16 allocation charges two bytes/unit to the cumulative 4 MiB DOM
budget. The existing script deadline, arena, IPC and timer limits still apply.
This is not a hard process/native/ArrayBuffer/RSS/CPU cap or a production
long-session allocation policy.

Snapshots add selection and focused state. Password value and selection are
redacted using actual null-namespace type identity. Selected attributes, ID/class
and unprefixed attribute selectors use null-namespace identity; a foreign
attribute with the same qualified name cannot shadow these native fields.
Snapshot JSON displays U+FFFD for isolated surrogate units. Trusted evaluate can
inspect exact value.charCodeAt positions; JSON.stringify preserves escaped units.

Generated events are untrusted and grant no user activation. No IME/composition,
modifiers/Tab traversal, clipboard, complete native form validation/file/browsing-context behavior,
contenteditable, undo/redo, visual/vertical/bidi editing or complete platform/task
semantics is claimed. type_text is one bounded controller task, not separate OS
keystroke tasks/microtask checkpoints. Selection task details, full WebIDL,
focus-fixup, layout and global UTF-16 DOM strings remain incomplete.

## Evidence and references

Eight Rust text-control tests include lossless split-surrogate storage,
normalization/dirty state/range modes, quota atomicity, native targets, password/
namespace identity and 1,000 randomized UTF-16 edit/caret invariant cases.
The existing mutation rollback test now restores selection/focus/commit state.

34 owned selection outputs pass Rook; Chrome shares 33. Rook follows HTML's dirty
flag step before an invalid-range exception; observed Chrome 159 leaves it unset.
That difference is explicitly retained. 35 further shared cases use actual
Chrome CDP keyboard default actions in fresh isolated contexts and a temporary
profile with its normal sandbox. They cover Unicode deletion/caret, insertion,
cancellation, readonly/maxlength and change/blur. Trust, legacy keypress, IME and
full keyboard equivalence are outside that contract. 46 real MCP authority/
recovery checks and nine Unicode pin/CDP read/write-deadline probes also pass.
These are bounded owned tests, not WPT, sustained fuzz or an audit.

The additional warm selection/typing case is a capability diagnostic. Published
Obscura v0.2.9 browser_type appends despite selection; Rook type_text replaces it.
The mismatch invalidates comparative metrics. Five shared profiles, including native POST in checkpoint 0.15,
are the eligible Obscura performance comparisons; see WARM-BENCHMARKS.vi.md.

References: [HTML selections](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#textFieldSelection),
[textarea value model](https://html.spec.whatwg.org/multipage/form-elements.html#the-textarea-element),
[Input Events](https://w3c.github.io/input-events/),
[pinned segmentation library](https://docs.rs/crate/unicode-segmentation/1.13.3),
[Unicode data](https://www.unicode.org/Public/17.0.0/ucd/emoji/emoji-data.txt).

```sh
python3 examples/editing.py artifacts/rook
python3 scripts/check_text_controls.py artifacts/rook
python3 scripts/check_editing.py artifacts/rook
```

Checkpoint 0.15 adds native scalar form association and GET/POST submission;
see [FORMS.md](FORMS.md) for the supported models and remaining constraints.

Checkpoint0.31 adds native current-focus Tab/Shift+Tab, per-press modifiers and
selection extension with CSS/native-identity guards. See [KEYBOARD-NAVIGATION.md](KEYBOARD-NAVIGATION.md)
for the actual API, Chrome transport configuration, lifetime bounds and remaining
focus/platform limitations. The full browser goal remains active.
