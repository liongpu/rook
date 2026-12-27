# Incremental HTML tree construction checkpoint 0.39

Historical table checkpoint. Checkpoint0.40 adds shared document/fragment
formatting and expands the oracle to130 cases; see [FORMATTING.md](FORMATTING.md).

Rook's original Rust document builder now keeps table, table body, row, cell,
caption, column-group and template insertion state across tokenizer calls and
blocking script/resource suspension. Implicit tbody/tr/colgroup elements enter
the same native DOM arena and quota/revision/policy paths as authored elements.
This extends document parsing; the earlier fragment builder is still separate.

Table character tokens accumulate across adjacent tokenizer outputs. An entirely
ASCII-whitespace run stays in the table; a mixed run is inserted using the native
foster location. Text is flushed before the next non-text token or EOF. Insertion
coalesces with the preceding native text sibling, including when inserting before
a table. The location is recomputed from the actual table/template parent, so a
blocking script that moves a table changes where later text is inserted. No
precomputed parent supplied by page getters is trusted.

Foreign end tags delegate HTML ancestors back to the insertion-mode dispatcher
before any pop, preserving table/cell state across namespace boundaries.
Structural starts/ends close cells, rows, sections and captions with native table
scope checks and bounded token reprocessing. General scope barriers prevent an
end tag inside a cell from closing an outer container. Duplicate body/html tokens
merge missing attributes without resetting the parser stack or replacing earlier
values; a late head end tag cannot erase table state. Nested tables in cells,
column whitespace prefixes, hidden-input exceptions and template content are
covered by the owned corpus. Body/head/root construction remains an incomplete
HTML subset outside these implemented paths.

Current HTML parsing no longer uses the older in-select/in-select-in-table modes.
Select descendants use in-body handling and implied option/optgroup closures;
generic elements can remain inside options. Native table stack clearing still
removes open selects before structural table tokens. Nested selects and input
starts use native scope, including template boundaries. This does not implement
the full customizable-select DOM/widget/rendering model. The current
[HTML parsing standard](https://html.spec.whatwg.org/multipage/parsing.html)
is the algorithm reference; behavior is independently checked with Chrome159.

The host still resumes at the exact parser/script boundary. Earlier text and
implicit nodes are visible to the script, later cells/controls are not; no prior
script is replayed after an external resource reply. Implicit elements go through
the loader's native inserted-policy scan. Template scripts stay inert and
conservative CSP encountered in a cell blocks subsequent script preparation and
execution. The builder gains no network/file/process authority.

| Scope | Bound |
| --- | --- |
| Source | 256 KiB UTF-8, existing tokenizer/attribute bounds |
| DOM | 4,096 nodes, depth 128, 4 MiB native DOM accounting |
| Pending table text | 256 KiB |
| Tree lifetime | 4 Mi accounting credits, charged as 1 + 16 x open-stack length per admitted/reprocessed token |
| Mode transition loop | 16 dispatch steps per invocation; implicit table reprocessing also spends lifetime credits |

Existing V8/parser execution and broker deadlines remain. These are accounting
and deadline protections, not hard native allocator/RSS/CPU limits. Parser errors
can reject a partially constructed document; no atomic whole-document success is
promised. Actual MCP probes verify rejection and fresh-document recovery for node,
depth and work exhaustion.

The entire unmodified WPT `tables01.dat` file is retained: all 19 expected trees,
source strings and upstream error annotations. The pin is WPT revision
`34606f66d07b707f636765459aa6a9cf2ec165c1`. Source, format README and upstream BSD
license are retained with URL/size/SHA-256/Git-blob pins in
[html-tree-tests.json](../build/html-tree-tests.json); build and post-clean gates
verify them offline. No upstream parser or runner code is used.

Those 19 trees and 28 additional owned document trees are compared against native
Rook over actual HTTP and fresh disposable Chrome contexts. Exact trees include
namespace, attribute, comment and text placement. Both engines must independently
match the expected contract. All 19 WPT trees and all 28 owned outputs pass in
this checkpoint. Error positions/error APIs, complete doctypes/quirks, other WPT
files, tokenizer states and full HTML5 conformance are not assessed by this file.

Additional evidence includes 18 actual MCP/native checks for script boundaries,
script-driven relocation, no replay, native refs, inert templates/CSP, session and
fresh-load state, and quota rejection/recovery. A deterministic 2,000-input malformed
table/template corpus checks native parent/child/depth invariants and bounded
completion. This is a regression smoke, not sustained fuzzing or a security audit.

`python3 examples/html_table.py artifacts/rook` runs an owned HTTP form with omitted
tbody/cell/row end tags. A blocking external script checks preceding cells, verifies
the later submitter is absent, then moves the table. AI fills the native input and
clicks the later button; the server must receive exactly `person=Rook` and return
Hello Rook. Wire capture also requires exactly one external script GET. This
semantic example is not a native table-layout/paint test or a new eligible
Obscura performance profile. Existing cold, two independent warm, old/new A/B and
native PNG measurements are rerun on the complete new pair.

Still required: full HTML tokenizer and initial/head/body/frameset/doctype/quirks
algorithms, formatting reconstruction/adoption agency, parser form-owner overrides,
all fragment/context rules and convergence of the two builders, streaming write/
reentrancy, full WebIDL/events/agent clusters/frames, table/grid/positioned layout,
accessibility/desktop, broad WPT/Test262, sustained fuzz/sanitizers/independent
review, hard native quotas, V8 heap sandbox and signed release/update gates.
The complete browser goal stays active.

Checkpoint0.45 adds original outer document/head/body/after-body/frameset phases,
lazy roots, EOF/LF behavior and inert PI. See [DOCUMENT-TREE.md](DOCUMENT-TREE.md)
for current scope and script-off/Chrome evidence. The broader historical pending
items above do not mean these newer bounded subsets are absent; full in-body,
fragment, frame-context and HTML5 conformance are still open.

Checkpoint0.46 adds shared Ruby recovery, frameset-context fragments and a broader
634-setting document/context/script-mode corpus with an independently checked
original test reader. See [BODY-PARSING.md](BODY-PARSING.md). Full construction,
context convergence, encoding and production security remain open.
