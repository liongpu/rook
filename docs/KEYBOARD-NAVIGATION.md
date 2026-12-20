# Native keyboard navigation: checkpoint0.31

`rook_press_key(session,key,ref?,modifiers=[])` targets current native document
focus. An optional current ref retains the earlier behavior of focusing that
native element first. Modifier strings are distinct Shift,Control,Alt,Meta, at
most four. They apply to one press and are never sticky. Keys are logical Unicode
scalars or named supported controls, including Tab. This does not map a physical
keyboard layout or create trusted user activation.

Rust owns focus eligibility, signed HTML tabindex parsing, positive-index order,
DOM-order zero-index stops and radio grouping by actual form owner/name. Disabled,
inert, hidden and native CSS display/visibility guards apply. Negative tabindex
remains programmatically focusable. Known rendered SVG types accept explicit
index; custom namespaces, unknown SVG types and MathML remain conservative.
Presentation clones under SVG defs do not become independent document stops.

Tab and Shift+Tab run after cancellable keydown. Handler changes to native focus
are observed before choosing the next stop. Text is selected before the target's
focus listeners run. Keyup targets the new native active element. Shift extends
native UTF-16 text selections while preserving the anchor across direction
changes; Meta+A selects all in this macOS profile. Control/Alt/Meta suppress plain
text insertion and Enter/Space activation defaults. Other OS editing shortcuts,
IME, keypress, comprehensive specialized controls and physical gestures are open.

Focus order, modifier flags and default actions do not use page-overridden
querySelector/focus/getComputedStyle/JSON or inherited option properties.
Page-dispatched KeyboardEvent does not acquire controller defaults. Native
revision/snapshot epochs invalidate old refs; changed focus revokes old-coordinate
PNG activation. Session state and document lifetime credits remain independent.
Sequential focus has4096 moves and4M scanned DOM nodes per document, in addition
to existing DOM/CSS/task bounds. A fresh document resets those credits. These are
own accounting limits, not hard CPU/RSS/long-session production isolation.

Owned actual-input Chrome cases cover ordering, radio groups, CSS filtering,
negative starting points, cancellation, reentrant focus, SVG, keyup retargeting,
selection and modifier data. Meta+A supplies the macOS native selectAll editing
command to CDP, as a keyboard transport adapter. It does not modify selection with
page JavaScript. The [Playwright Chromium adapter](https://raw.githubusercontent.com/microsoft/playwright/main/packages/playwright-core/src/server/chromium/crInput.ts)
also supplies platform editing commands. No input-transport performance parity is
claimed. Native authority probes and an actual HTTP form ->Tab/type/Tab/Enter
->broker POST example supplement these reference outputs.

Rook stops at the document viewport at each focus-order boundary. Browser chrome,
frame/shadow scopes, full sequential starting-point bookmarks after node removal,
contenteditable editing, complete CSS focus fixup and full HTML/UI Events behavior
remain open. Headless Chrome browser-UI boundary behavior can differ across cycles;
owned reference cases use fresh contexts, not a desktop/chrome-focus claim.
An enabled control inside a disabled fieldset's first legend remains eligible for
focus and activation. Subsequent legends and controls elsewhere in the disabled
fieldset retain the disabled action gate. The full goal stays active.

References: [HTML focus navigation](https://html.spec.whatwg.org/multipage/interaction.html#sequential-focus-navigation),
[UI Events](https://w3c.github.io/uievents/).
