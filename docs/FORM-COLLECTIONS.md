# Form and select collections: checkpoint 0.36

Rust owns membership, form/radio ownership, checked state, option selection and
mutations. V8 exposes `document.forms` (HTMLCollection), `form.elements`
(HTMLFormControlsCollection), retained live RadioNodeLists, `select.options`
(HTMLOptionsCollection) and `select.selectedOptions` (HTMLCollection). Each
owner's collection is SameObject; radio group views stay live after the current
lookup would return a single element or null. ID/name matches are deduplicated
per element. External controls follow current native form ownership and tree
order; image inputs remain excluded from form.elements.

RadioNodeList inherits NodeList iteration and has native value get/set: the first
checked radio's value, or the first matching radio selected by an assignment.
Non-radio members remain in the list but do not determine its value. Assignment
does not invent input/change events. A native aggregate index resolves checked
radio groups once, including a 3,000-member regression case.

HTMLOptionsCollection supports bounded length, selectedIndex, add/remove and
indexed setters. Select mirrors these indices without consulting a page override
of its options getter. It forwards item/namedItem/add; remove() without an
argument removes the select itself. Options.remove requires an index. Indexed
null/undefined removes an option, padding creates blank options, optgroup
insertion preserves the reference node's parent, and native replacement/moves
retain node identity. New Option requires construction, separates defaultSelected
from selected, and exposes normalized option text/value, label, index and form.
HTML ASCII whitespace is collapsed; script descendants do not contribute text.

The bridge validates native HTML namespaces/receivers, not page instanceof
answers. Inserted roots pass the existing native connected CSP/script policy
before script execution is flushed. The actual MCP checks cover connected inline
script execution once, conservative inserted CSP blocking, stale AI refs after
option mutations, separate sessions, oversized length/index refusal and fresh
world recovery. Collection accounting from COLLECTIONS.md remains in effect;
option padding also checks the 4,096-node arena bound before allocation. These
are accounting bounds, not hard native CPU/RSS caps.

42 owned cases run against fresh Chrome159 contexts: 40 shared expectations and
two explicitly retained differences. The HTML indexed setter calls DOM
replacement; Chrome159 throws NotFoundError after removing a root option when
its next sibling is an optgroup, while Rook completes the tested replacement.
Separately, Rook's Proxy facade refuses an explicitly nonconfigurable indexed
definition; Chrome accepts the native setter while ignoring those flags. These
are not included as shared-output parity. Existing readonly Proxy/first-ID/name
reference differences from COLLECTIONS.md still apply. The standard algorithms
are [HTML collections](https://html.spec.whatwg.org/multipage/common-dom-interfaces.html#the-htmlformcontrolscollection-interface)
and [options collections](https://html.spec.whatwg.org/multipage/common-dom-interfaces.html#the-htmloptionscollection-interface).

`python3 examples/form_collections.py artifacts/rook` opens an owned HTTP form.
AI fills a name, clicks a radio, and waits for a timer retaining the live views.
The page adds a selected option and submit button; AI clicks that new button.
The fixture verifies the actual POST body `person=Rook&g=b&choice=c` and response.
The corresponding functional command retains its checked output; this example
is not an Obscura comparative performance profile.

## Private wrapper factory correction

A disposable realm on validated0.35 demonstrated that replacing the superclass
of a public HTMLInputElement constructor could observe the token forwarded by
an internal derived constructor. That token could construct a fake Node brand
for native document ID0. No broker authority or OS sandbox escape was established.
Node/collection factories now allocate from original prototypes with captured
Object.create and register private WeakMap brands directly. They do not execute
page-mutable constructor superclass chains. Text/Comment/DocumentFragment public
constructors use the same native factory and preserve subclass prototypes and
EventTarget branding. Select's indexed proxy also has the native event brand.

Nineteen actual MCP checks include six constructor-chain regressions, forged
constructor refusal and public subclass/event behavior. The scoped original
baseline proof is retained in validation discovery diagnostics, without logging
the private token value. This fix does not establish that all prototype/FFI or
security attack surfaces have been audited.

Still open: form element legacy named/indexed access and past names, full WebIDL
legacy-platform behavior, arbitrary DOM option insertion/removal selectedness
and all dirty-state transitions, custom element internals/shadow trees, complete
form constraints and specialized controls, cross-document adoption, sustained
fuzzing and independent audit. The browser goal remains active.
