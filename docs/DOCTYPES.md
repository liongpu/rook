# Native document types and modes0.43

The Rust tokenizer now emits the DOCTYPE name, optional public/system identifiers
and force-quirks flag. Original state transitions handle quoted identifiers,
missing whitespace/quotes, abrupt `>` and EOF, including the special bogus tail
after a closed system identifier. ASCII letters in names fold; non-ASCII letters
remain unchanged. NULL becomes U+FFFD inside the three identifiers, character
references stay literal, and document input normalizes CR/LF and consumes an
initial BOM. Fragment input retains a leading BOM as text.

Initial/before-html/before-head processing places comments in the appropriate
document/root position, ignores leading ASCII whitespace and accepts only the
first initially placed DOCTYPE. A missing/invalid initial declaration chooses
quirks; legacy public/system identifiers choose quirks or limited quirks according
to the [HTML initial insertion rules](https://html.spec.whatwg.org/multipage/parsing.html#the-initial-insertion-mode).
Native mode is fixed after parser selection, including when page code removes or
replaces the doctype. It is available before a parser-blocking script runs.
Fragments inherit their owner document's mode and discard DOCTYPE tokens.

The native mode drives ASCII-insensitive ID/class selectors and live class
queries in quirks. getElementById and attribute selectors remain exact. CSS uses
the same native selector engine; a start table closes p only outside quirks.
Limited quirks reports CSS1Compat and uses standard selector matching. This does
not implement all quirks/limited-quirks layout, CSS lengths, viewport/body/table
sizing, image-baseline rules or arbitrary-site fidelity.

DocumentType is a native node10 with private wrapper identity, readonly
name/publicId/systemId, null textContent/nodeValue and ChildNode mutations.
Document.doctype follows actual current document children. Document.compatMode
reads native state; document.implementation exposes a same-object scoped
DOMImplementation.createDocumentType. Public constructor superclass poisoning
does not enter native wrapper factories. Node constants are installed as readonly
properties on the constructor and prototype. Programmatic names follow the
current [DOM doctype name validation](https://dom.spec.whatwg.org/#valid-doctype-name),
including an empty name; this is separate from parser mode selection.

Pre-insert checks enforce one element and one preceding doctype on a document,
reject text there and reject doctype children in elements/fragments. They run
before detachment. Reinserting an existing document element or doctype can still
fail pre-insert validation, including a self anchor; the existing native regression
and an actual HTTP/Chrome case both require these errors. Replacement and
replaceChildren exclude only the prescribed removed children. A temporary
discovery implementation incorrectly excluded moving nodes; direct Chrome and
the [DOM pre-insert rules](https://dom.spec.whatwg.org/#concept-node-ensure-pre-insertion-validity)
caught that mistake before the retained functional/measurement run.

All DOCTYPE identifiers are inert strings. They never fetch a DTD, read a file,
resolve an external subset or grant network/process authority. Nodes and all
identifier bytes join the existing8192-node/4MiB cumulative DOM accounting,
256KiB HTML input and IPC/V8/result/deadline limits. Actual page-caught node and
byte quota faults remain fatal to the operation and recover in a fresh document.
These are accounting bounds, not native hard CPU/RSS isolation.

The full unmodified WPT doctype01.dat at revision
34606f66d07b707f636765459aa6a9cf2ec165c1 is pinned in build/doctype-tests.json
under the existing BSD notice.37 entire document trees run natively and through
owned HTTP against disposable Chrome contexts. Upstream parse-error metadata is
retained; error-position APIs and the upstream harness are not implemented.
118 owned HTTP/Chrome contracts cover modes, malformed recovery, prolog order,
DOM interfaces/mutations, selector/CSS/live views and document/fragment table
behavior.55 legacy quirks prefixes,2 limited prefixes and3 exact public IDs were
independently extracted as facts from the HTML standard, including mixed case,
and retained as explicit owned source/expected cases. The corpus is not generated
from Rook's mode table. All155 outputs are shared in this checkpoint.

Six new native units and the full pinned tree unit include1500 deterministic
malformed-input samples, mode persistence and parser-script boundaries, Unicode
and EOF states, native hierarchy/atomic rejection, accounting, selectors and
fragment inheritance.17 actual MCP probes check inert identifiers, forged public
getters/types, private factories, stale refs, session isolation and quota recovery.
The owned `python3 examples/doctype.py artifacts/rook` workflow requires a quirks
mode/class-query branch before AI fill/click can POST exactly person=Rook&go=yes;
the destination reports Hello Rook. Cold/warm/A-B/PNG measurements stay separate.

DOMImplementation lacks createDocument/createHTMLDocument. Cross-document
adoption/import/clone, XMLSerializer, XML documents, global UTF16 and full
WebIDL remain open. The general tokenizer's comment/processing-instruction/raw
text/encoding recovery and insertion modes are not complete. Full HTML5/WPT,
frames/origins/scheduler, layout/desktop, hard native quotas, sustained fuzz,
sanitizers/audit, V8 heap sandbox and signed releases/updates remain required by
the active full browser goal.
