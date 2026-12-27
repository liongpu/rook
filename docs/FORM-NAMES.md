# Form names and live descendant views0.42

Rook's Rust document now owns the form past names map. Reading a single named
control or associated image remembers that native node under its old name/ID.
Renaming the control does not erase that association. A current matching control
has priority over an image or past entry; a new single candidate replaces the
old mapping. Multi-match getters return a live RadioNodeList without creating a
past entry. Grouped control/image lists retain their original category when the
matching set changes.

Owner changes revoke remembered entries immediately, including transient detach
and reinsertion before another read. Structural operations, explicit form
attributes and first-ID changes all participate. A shared subtree can preserve
its owner and aliases, while moving only the form/control or disconnecting an
externally associated control can revoke them. Batch quota rollback restores
alias semantics with topology; spent lifetime work is not refunded. Reservations
precede writes for ordinary/fragment insertion, replacement and relevant
attributes. This is native state with native IDs, not page-owned JS properties.

Supported names follow tree order, current ID then name, then past-entry age.
A separate name epoch invalidates name metadata without pretending that a getter
mutated the DOM. Readonly indexed/named descriptors, own keys, own expandos,
define/set/delete, different receivers and extensibility use the current scoped
[WebIDL legacy platform rules](https://webidl.spec.whatwg.org/#legacy-platform-object-abstract-ops)
and [HTML form named getter](https://html.spec.whatwg.org/multipage/forms.html#dom-form-nameditem).
The existing private Proxy binding suffices for these readonly form operations;
no V8 interceptor/unsafe callback was added. This does not complete other legacy
platform objects, all WebIDL reflection/conversion or full browser conformance.

| Native accounting | Bound |
| --- | --- |
| Remembered names | 8,192 entries/document |
| Live past-name estimate | 1 MiB:1 KiB/form bucket plus96 + UTF8 key bytes/entry |
| Named lookup/enumeration/owner-repair lifetime | 4 Mi credits |
| Name metadata output | 128 KiB |
| Collection retained-query lifetime | 4 MiB UTF16 bytes |

Existing8192 nodes/depth128/DOM4MiB, collection16K objects/1M static items/4Mi
visits, V8/IPC/output/deadline bounds also apply. Empty maps skip repair scans;
repair reserves for the document, unique remembered targets and alias entries
before mutation. These estimates and deadlines do not establish hard allocator,
CPU or RSS isolation. Native units independently exercise entry/byte limits and
atomic topology/attribute failure; actual MCP verifies work/query quota rejection
and fresh-document recovery. Page catch blocks cannot hide fatal native quotas.

Native live getElementsByTagName/NS/ClassName and Document.getElementsByName now
use the existing collection machinery. Descendants exclude the queried element
and template contents; foreign namespaces and HTML-only name matching are
explicit. Tag queries fold the HTML name once and compare qualified names
without constructing a string per element. Up to four distinct required
classes are matched directly against borrowed tokens. Larger queries use
set intersection to bound the number of scans. Each live read still charges
the full document traversal budget, including empty and unmatched queries.
Namespace query encoding does not invoke page Array.prototype.toJSON. Native
name metadata ignores public getters. Checkpoint0.43 adds native document mode and quirks class folding; see
[DOCTYPES.md](DOCTYPES.md). XML documents, full global UTF16, shadow/flat-tree
traversal, full quirks layout and broader collection WebIDL remain incomplete.

The previous global HTMLElement.name reflector was removed. Seventeen relevant
interfaces now have typed native name reflectors; span/option assignments remain
ordinary expandos. Eight additional wrappers expose name reflection only; they
do not enable frames, plug-ins, map/image-map behavior, shadow/slots or complete
interface implementations. Native factories still avoid public superclass
constructors, and poisoned getters/descriptors cannot change native AI actions.

Three complete unmodified WPT files are pinned at
`34606f66d07b707f636765459aa6a9cf2ec165c1` in build/form-names-tests.json under
the retained BSD notice. An original reduced synchronous test/assert/cleanup shim
serves them over owned HTTP. All20 groups/194 assertions pass natively. Installed
Chrome159 passes17/20 groups; its three definition/expando failures are retained,
not relabeled as standard passes. Independent direct owned probes reproduce the
reflected return, own-key, expando and past-name differences. This is not the
upstream harness or full WPT/ShadowDOM conformance.

There are39 owned cases.30 of42 file/owned outputs are shared; one upstream file
and11 owned cases have explicit Chrome159 reference differences linked to the
primary rules. None is used for a performance comparison. The retained0.41 pair
passes12/42 file/owned contracts and1/20 upstream groups. Both actual outputs,
errors, source/executable pins and normal Chrome exit are retained in the report.

The owned HTTP example `python3 examples/form_names.py artifacts/rook` requires
AI fill/click followed by page lookup through a remembered name after rename.
The click handler cancels submission unless that lookup succeeds, appends ! to
the current value and submits through the original prototype method. Captures
must be exactly GET / then POST /receipt with person=Rook%21&go=yes. Sixteen
actual MCP checks cover authority, clobbering, getter/constructor poisoning,
refs, isolated state and both runtime quotas. Cold/warm Obscura, old/new A/B and
native PNG measurements remain separate and are rerun on the complete pair.

Full goal stays active: full HTML tokenizer/insertion/doctype/quirks, global
WebIDL/UTF16, shadow/frames/origins/scheduler, layout/desktop, broad WPT/Test262,
sustained fuzz/sanitizers/review, native hard quotas, V8 heap sandbox and signed
packaging/update gates still require implementation and evidence.
