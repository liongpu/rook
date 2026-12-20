# Native labels: checkpoint 0.33

Rust owns label/control association. An HTML label's explicit `for` uses the first
matching element ID in the same tree, even when that element is not labelable;
without `for`, the first built-in labelable descendant is used. Empty/unresolved
explicit targets do not fall back to descendant controls. Associations are read
from current native tree, namespace, ID/type attributes and form ownership.

V8 exposes `HTMLLabelElement`, `control`, `form` and reflected `htmlFor`. Invalid
receivers fail. Un-IDed labels and their `for` attributes now appear in native AI
snapshots, so an agent can act on ordinary form labels. These are bounded native
DOM reads; a page-owned property/getter cannot redirect privileged activation.

Semantic label click and native point click forward an uncancelled click to the
associated control, focusing it when eligible. Native event ancestry is captured
before dispatch; control association is resolved after label handlers. Interactive
descendants suppress forwarding. Control availability/navigation are rechecked
after handlers/focus; existing activation recursion, checkable rollback, lifetime
ref/frame and session guards remain active. Input/change follow the current
checkable default. Arbitrary synthetic `dispatchEvent` default actions are still
outside the existing dispatch subset.

The behavior is based on the [HTML label rules](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
and separately checked against the installed, code-pinned Chrome. Owned reference
cases cover ID order, explicit/implicit association, built-in types, mutation,
interface/receiver checks, cancellation, focus/event order, interactive descendants
and reentrancy. Native MCP probes additionally exercise getter/method overrides,
foreign/stale refs and stale frames, point hit -> text input -> checkable label ->
actual HTTP form POST, navigation policy/deadline and fresh-document recovery.
The raw reports contain exact inputs, executable/Chrome hashes and outcomes.

Checkpoint 0.35 now adds built-in `control.labels` live NodeLists; see
[COLLECTIONS.md](COLLECTIONS.md) for actual contracts/reference differences.
Remaining work includes custom element internals,
shadow roots, accessible-name computation, full mouse/pointer/gesture semantics,
detached action behavior and complete HTML/WebIDL conformance. Existing action
availability remains conservative for hidden/inert/disabled states. Native walks
inherit the document's 8192-node/128-depth bounds and worker deadlines; these do
not prove hard CPU/RSS isolation or production security. Label-specific latency,
render fidelity and comparative browser performance are separate measurements.
The full browser goal remains active.
