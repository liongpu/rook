# Declarative Shadow DOM

Rook's document parser attaches named-slot shadow trees for eligible HTML hosts
with an `open` or `closed` declarative template. Each shadow root has its own
DOM tree. The renderer projects that tree together with assigned light DOM
children. Document queries, light DOM serialization and template fragments
retain their existing tree semantics.

The first matching slot receives direct text and element children. A slot with
zero assignments renders its fallback. Styling, layout, painting and hit-testing
use the projected tree. Selectors within each stylesheet keep their raw
tree scope and resolve `:host` against that scope's host. Supported functional
selectors accept compound arguments and bounded `:not()` lists. Focus updates
invalidate the cascade, including `:focus-within` for assigned descendants.

Page-facing hits and focus results retarget at shadow boundaries. Event dispatch
freezes a native path through named slots, shadow roots, and hosts before running
listeners. A composed event can cross its originating shadow root. At each
boundary the dispatcher adjusts the target, related target, and event phase.
Listeners outside closed roots receive a filtered `composedPath()`. Dispatch
ancestry is limited to 512 entries, with a separate bound on slot lookup work. Point
activation can focus the enclosing control while keeping the original click
target for listeners in that tree. Link and form-control activation can come
from an ancestor on that frozen path. A canceled event suppresses the default
action.

Styles in the shadow tree use the existing inline-style CSP permission.
Resource loading and script execution inside declarative templates remain
limited to the existing parser and broker scope.

JavaScript can read open declarative roots through `Element.shadowRoot` and
attach named roots in either mode through `attachShadow`. Reattaching to a
declarative root in the same mode clears its contents and returns the same
object. The root exposes `host`, `mode`, `activeElement`, `innerHTML`, and
fragment queries. `getRootNode` distinguishes local and composed ancestry.
`assignedNodes` and `assignedElements` support fallback flattening. A light DOM
node's `assignedSlot` exposes its slot in open roots. Inserting a shadow root
as a fragment moves its children and preserves the root and host relationship.
`Document.adoptNode` supports moving ordinary nodes between documents and
rejects direct adoption of a shadow root.

The element cascade retains ordinary selectors in valid lists containing
supported terminal pseudo-element selectors, including `:before` and `:after`.
Scoped `::before` and `::after` styles generate presentation-only boxes.
Point hits retarget to the originating element before crossing a closed root.
Custom elements, `::slotted`, manual assignment, clone and serialization flags,
delegated focus, slotchange, sequential focus scopes, and brokered subresources
within shadow trees remain open. Fragment parsing keeps
declarative templates and inserted scripts inert.

```sh
target/benchmark-env/bin/python -B scripts/check_declarative_shadow.py path/to/rook \
  --output reports/shadow-dom/references.json
```

Run the comparison in the pinned reference environment described in
[REFERENCE-BROWSERS.md](REFERENCE-BROWSERS.md). The same HTTP fixture exercises
geometry, pixel values, hit retargeting, selector scope, focus and attribute
changes. The comparison records an observed Firefox focus-style difference
separately from the shared stages.

```sh
target/benchmark-env/bin/python -B scripts/check_shadow_root_api.py path/to/rook \
  --output reports/shadow-api/references.json
```

The API fixture checks the shadow reset against live geometry, exercises
declarative and imperative roots and assigned nodes, and verifies script
behavior and policy isolation. Dynamically appended classic scripts inside a
shadow tree have no `document.currentScript` reference.

```sh
target/benchmark-env/bin/python -B scripts/check_shadow_events.py path/to/rook \
  --output reports/shadow-events/references.json
```

The event fixture compares open and closed roots, slotted targets, host capture
and bubble phases, related-target filtering, path preservation through DOM
mutation, and native point dispatch in Rook.

```sh
target/benchmark-env/bin/python -B scripts/check_point_activation.py path/to/rook \
  --output reports/shadow-events/point-activation.json
```

This fixture compares native coordinate clicks in the three engines, including a
link's descendant, a closed-root slot, a nested submitter, cancellation, and DOM
mutation during dispatch.
