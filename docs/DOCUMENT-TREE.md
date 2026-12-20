# Native outer document phases and processing instructions: Rook 0.45

The original Rust builder now attaches html/head/body only when parsing reaches
those insertion steps. Scripts in head see a null body. Metadata after head uses
the original head pointer, including a removed head; script-removal of the html
root is not silently undone. Comments after body belong to html, comments after
html belong to Document, and trailing non-whitespace resumes the open body stack.

Initial/before-html/before-head/in-head/in-head-noscript/after-head/body/after-body/
after-html and legacy frameset phases cooperate with the existing table/template,
foreign-content and formatting algorithms. EOF flushes pending table characters
before creating implicit roots. Accepted pre/listing/textarea starts ignore only
a single LF in the next emitted character token, including a decoded reference;
a comment cancels the rule. This is not a complete in-body/fragment/HTML5 parser.

Legacy frameset/frame nodes are DOM only. document.body can return frameset and
body-replacement respects the supported frameset-ok rules. There are no child
browsing contexts, frame downloads, frame scripts or frame rendering. A frame
start in ordinary body/fragment parsing is ignored. Do not use these DOM results
as frame compatibility or cross-origin isolation proof.

Native ProcessingInstruction node7 stores inert target/data, participates in
ChildNode operations, invalidates native AI refs on data changes and is excluded
from ancestor textContent and :empty element content. Parsed HTML PI targets and
programmatic XML Name validation are separate. Data/nodeValue/textContent and
length, Document.createProcessingInstruction and the modern constructor use
private native wrappers. HTML serialization writes <?target data?>. Target names
are limited to256 UTF-8 bytes; ordinary DOM bytes/nodes/depth/work/IPC limits apply.
No PI pseudoattribute API or stylesheet loading, CharacterData appendData/
replaceData, complete WebIDL/UTF16/XML/encoding support is implemented here.

The trusted local session.create/rook_session_create call accepts optional
scripting_enabled (boolean, default true), fixed for that isolated session.
False changes HTML noscript parsing and blocks page inline/external scripts and
handlers. The setting survives navigation/load and is distinct from CSP, which
only restricts execution. Explicit trusted-client evaluate remains available.
It does not grant website access to the control transport or native parser flag.
A direct trusted page Request can supply the same optional setting.

## Checked evidence

The complete unmodified WPT tests1.dat112 and processing-instructions.dat124
sources are pinned at34606f66d07b707f636765459aa6a9cf2ec165c1 in
build/document-tests.json. The existing BSD license and offline source/Git-blob
verification apply. Original Rook runners execute the raw HTML via owned HTTP;
both Rook and Chrome honor #script-off metadata, using a session setting and CDP
Emulation.setScriptExecutionDisabled before navigation respectively.

Of the236 upstream cases,235 native trees match the upstream output. The long
attribute-name tests1 case77 hits the existing256-byte name cap. It remains in
the unmodified source and report as a resource-policy rejection, with the actual
native error and the full Chrome tree. It is not a standard or shared pass.

The36 owned contracts exercise intermediate script visibility, removed roots,
late metadata, EOF/table text, leading LF, PI factory/data/serialization/foreign/
fragment behavior, frameset rules and separate scripting/CSP behavior. The
installed Chrome159 rejects the modern PI constructor although the current DOM
standard defines it. That one declared native/Chrome difference is caught and
recorded explicitly, excluded from shared output counts and performance wins.
There are272 checked resource contracts overall:271 native standard outputs,
270 shared outputs, one constructor reference difference and one quota rejection.

Twenty actual MCP authority/recovery probes and examples/document.py cover inert
PI/unsupported frame IO, disabled HTTP scripts/handlers, per-session isolation,
stale refs, quota and recovery. AI navigates/fills/clicks a real owned POST form
whose submit guard requires the head/body parse observations. Native units also
exercise staging rollback and2000 deterministic malformed document/PI samples;
those are bounded smoke tests, not sustained fuzz or independent audit.

Reproduce after preparing the pinned build/benchmark dependencies:

```sh
python3 scripts/check_doctype.py target/release/rook --manifest build/document-tests.json --corpus benchmarks/document.json --output reports/latest/document-correctness.json
python3 scripts/check_document_isolation.py target/release/rook
python3 examples/document.py target/release/rook
```

reports/latest/document-correctness.json and document-isolation.json retain actual
outputs, source/binary/Chrome hashes and owned HTTP captures. The checkpoint gates
require260 release Cargo tests and126 helper/oracle/example commands. See
[VALIDATION.md](VALIDATION.md) and [benchmark methodology](WARM-BENCHMARKS.vi.md)
for the complete measured pair; this feature corpus itself is not a benchmark.

Primary algorithm references: [HTML tree construction and PI states](https://html.spec.whatwg.org/multipage/parsing.html),
[HTML serialization](https://html.spec.whatwg.org/multipage/parsing.html#serialising-html-fragments)
and [DOM ProcessingInstruction](https://dom.spec.whatwg.org/#interface-processinginstruction),
checked16 December2026. Full in-body recovery, HTML encoding, lifecycle, frame
contexts, standards breadth, hard native CPU/RSS limits, desktop, sustained fuzz,
independent audit and signed/update/release gates remain open. Full goal active.
