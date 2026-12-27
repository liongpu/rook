# Focus, events and keyboard: checkpoint 0.15

Rook owns focus identity and action eligibility in Rust. V8 exposes
HTMLElement.focus/blur/tabIndex and Document.activeElement, plus bounded
UIEvent/FocusEvent/KeyboardEvent constructors. Generated events are untrusted
(isTrusted=false) and grant no user-activation permissions.

## Native controls

`focus(session, ref)` and `press_key(session, ref, key)` use native
run/session/document/revision/epoch refs. MCP names are rook_focus/rook_press_key.
Supported keys: printable scalars, Enter, Escape, a single space, Backspace/Delete,
ArrowUp/Down/Left/Right, Home, End and PageUp/Down. Unknown keys are rejected before page execution; the realm survives.

Focus supports connected HTML input/textarea/button/select, anchors with href
and HTML elements with signed 32-bit integer tabindex. Hidden inputs,
hidden/inert/template ancestors, disabled targets and disabled fieldsets are
blocked natively. The first-legend exemption is pending. SVG/MathML focus,
contenteditable, CSS visibility, autofocus, shadow trees, frames and system/window
focus are pending. Rust stores an optional node ID. Detach/replacement and
disabling/inert mutations clear invalid focus; reinsertion cannot resurrect it.
Focus changes advance native revision. The mutation quota journal restores focus, selection and value-commit state
with topology/revision on atomic resource failure.

User-edited controls commit change after focus clears, before blur/focusout;
the wrapper then emits focus/focusin, with relatedTarget,
activeElement changes and reentrant focus checks. It does not overwrite a focus
change made by a handler. Rook eagerly clears focus on disabled/inert mutations;
Chrome retains focus in two same-task set/unset probes. Those are declared Rook
policy differences, not standard-conformance successes. Automatic invalidation
is silent; full focus-fixup event behavior remains pending.

Pressing a key focuses the authorized target first. A handler redirect/removal
prevents sending a key to that old target. Cancelable keydown/keyup then run.
Enter activates native HTML links/buttons after keydown; Space activates buttons
after keyup. Rust rechecks actual namespace/type/connection/focus/inert state
after handlers. Navigation intent stops the remaining controller input. Keyup otherwise follows
the current active element; a different element
receives no controller default action. Navigation still uses the network broker.

Native UTF-16 text editing/selection and InputEvent are documented in
[TEXT-CONTROLS.md](TEXT-CONTROLS.md). Full focus scopes, OS shortcut mapping, IME, legacy keypress, visual
scroll defaults and complete form validation remain pending. Native scalar GET/POST
submission now uses click/Enter defaults and the broker; see [FORMS.md](FORMS.md). Input
Enter listeners work; native implicit submission is pending. Fill retains
whole-value replacement and input/change without typing/focus. Existing click
retains semantic activation without mouse focus/hit testing.

## Event dispatch and limits

Private event state controls type/bubbles/cancellation/propagation. Dispatch
freezes the native ancestor path. Capture/target/bubble phases, eventPhase,
composedPath, stop/stopImmediate, passive and once are supported. Listener
identity includes capture. Removal during dispatch and once removal before
recursive invocation use captured internals. Page-overridden dispatch/focus/
removeEventListener do not replace controller operations. Full WebIDL, shadow
retargeting, AbortSignal listener options, comprehensive legacy interfaces and
ordering inline handlers among registered listeners remain pending.

Implementation references:
[DOM dispatch](https://dom.spec.whatwg.org/#concept-event-dispatch),
[HTML focus](https://html.spec.whatwg.org/multipage/interaction.html#focus),
[UI Events](https://w3c.github.io/uievents/).

## Evidence

Two Rust focus tests cover native identity, namespace/attributes, revision,
detach/reinsert and invalidation. The existing quota rollback test includes a
focused node moved before a depth failure. The interaction corpus has 31 common
Rook/Chrome output cases and two policy cases. Chrome executes after load in an
active document; absent focus/output fails the oracle. Reports keep
standard_expected=null for policy-only cases.

55 real MCP checks cover keyboard/timer workflows, keys, cancellation/defaults,
forgery, mutation/reentrant focus, stale/foreign refs, SSRF, session/navigation
reset, idle focus and deadline/recovery. The warm keyboard profile compares a
common handler/timer result with pinned Obscura. Its keyboard tool uses selector
and does not focus; focus, code/keyCode and native ref authority are outside that
shared output contract. This is bounded owned evidence, not WPT, sustained fuzz,
an audit or production security proof.

```sh
python3 scripts/check_interaction.py artifacts/rook
python3 examples/keyboard.py artifacts/rook
python3 scripts/check_fragments.py artifacts/rook --chrome --corpus benchmarks/dom-interaction.json --skip-extra --output reports/latest/interaction-correctness.json
```

Checkpoint0.31 adds native current-focus Tab/Shift+Tab, per-press modifiers and
selection extension with CSS/native-identity guards. See [KEYBOARD-NAVIGATION.md](KEYBOARD-NAVIGATION.md)
for the actual API, Chrome transport configuration, lifetime bounds and remaining
focus/platform limitations. The full browser goal remains active.
