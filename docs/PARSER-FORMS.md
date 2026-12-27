# Native parser form ownership0.41

Rook now keeps an original Rust form pointer across document tokenizer calls and
blocking scripts. Nested form starts are ignored while that pointer is set,
except inside template contents. A table form is inserted and immediately popped
rather than fostered around the table. A form end outside a template clears the
pointer and removes only that form from the open stack; it does not discard open
descendants. Template form closure uses scope and implied end tags.

The fragment builder uses the ancestor/context form pointer for start/end
handling, without importing document parser associations. Fragment controls are
associated normally when their staged tree is committed. Template context and
actual HTML template stack entries are distinguished from foreign namesakes.
Structural document/fragment dispatch is still separate.

Some malformed pages put controls outside the form's descendant tree, while the
parser still associates them with that form. Only these exceptional associations
need storage: a private Rust map of native control/image IDs to native form IDs.
The intended parent and form must share a tree; explicit null-namespace form
attributes suppress the historical override. Normal ancestor/form-attribute
ownership remains live. Native form collections, radio groups, FormData entries,
constraint aggregation and AI default submission use the same owner rules.

Moving a whole subtree containing form and controls preserves the exceptional
association. Removing or moving the form/control separately resets split owners
to ordinary association, including nearest-ancestor fallback. Reinserted forms
do not resurrect old associations. Attribute resets distinguish null namespace,
setting the same form value and removing an absent attribute. textContent,
fragment replacement and batch mutation paths also repair owner state.

No page getter, constructor, collection property or copied ID authorizes a submit.
A page can override public .form/.elements/getAttribute or clobber form.submit,
but AI activation/default submission still reads native state and revalidates
after click handlers. The broker still owns POST origin/redirect/body policy.

| Accounting | Bound |
| --- | --- |
| Exceptional owner entries | Existing8192 native DOM nodes |
| Owner repair work lifetime | 4 Mi credits/document |
| Structural repair reservation | 2 x (MAX_DEPTH128 +1) credits per exceptional entry |

Reservation happens before topology changes. Atomic fragment staging and native
batch quota rollback preserve owner entries and topology on failure; work spent
is not refunded. Empty owner sets and fresh node insertion avoid global repair
scans. These conservative accounting/deadline protections do not establish hard
native CPU/RSS isolation. No child file/network/process authority is added.

Current HTMLFormElement indexed/named reads cover native listed controls, live
multi-match RadioNodeList and fallback associated images. New fieldset/object
classes and output.form expose native ownership. This facade remains incomplete:
past-name persistence, complete legacy descriptors/enumeration/set/delete,
custom-element/shadow/cross-document forms and full WebIDL are still required.

The algorithm references are the current
[HTML parser](https://html.spec.whatwg.org/multipage/parsing.html#form-element-pointer)
and [form association rules](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#association-of-controls-and-forms).
Five complete unmodified WPT source files from revision
`34606f66d07b707f636765459aa6a9cf2ec165c1` are retained with exact byte/SHA256/Git
blob pins in build/form-owner-tests.json and the existing WPT BSD notice.
An original bounded runner serves them over owned HTTP, replacing only the two
harness URLs with a reduced synchronous test/assert shim. All17 registered test
groups/66 assertions execute in native Rook and independent disposable Chrome159.
This does not execute the upstream WPT harness or establish full WPT conformance.

There are27 additional owned document/fragment/mutation/named cases.31 of32
file/owned outputs are shared. One explicit reference difference is a template
fragment inside an ancestor form: current HTML defines parsing-template-contents
to include a template fragment context, so Rook preserves the nested forms;
Chrome159 drops them. Both actual results are retained; this contract is not used
for any comparative performance metric. The retained0.40 pair passes8/32 on this
same expanded contract; its upstream groups pass2/17. Native Rust adds3,000
malformed-input invariant samples and atomic/resource regressions. These bounded
checks are not sustained fuzzing or an independent security audit.

Actual MCP adds16 authority/quota/recovery checks. The owned HTTP example
`python3 examples/parser_form.py artifacts/rook` requires GET / then exactly POST
/receipt with person=Rook&go=yes from controls outside the empty form subtree.
Old/new A/B, cold Obscura, two independent warm Obscura and native PNG measurement
are separate; no new performance profile or win is inferred from these examples.

Full goal remains active: complete HTML tokenizer/insertion/doctype/quirks,
legacy forms/WebIDL, frames/origins/scheduling, layout/render/desktop, broad
WPT/Test262, sustained fuzz/sanitizers/review, hard native quotas, V8 heap sandbox,
and signed packaging/update gates still need implementation and verification.

Checkpoint0.42 implements native past-name persistence and scoped readonly form
property descriptors/enumeration/set/delete, plus native live descendant views.
See [FORM-NAMES.md](FORM-NAMES.md) for actual standard/reference differences and
remaining broader legacy WebIDL/ShadowDOM/quirks/interface work.
