# HTML formatting checkpoint 0.40

Rook now shares one original Rust active-formatting list, reconstruction and
adoption-agency implementation between its document and fragment builders.
Malformed `<p><a href=/next>x</p>y</a>` produces two native anchors with the
original destination, so AI snapshots and clicks follow the repaired DOM.
All fourteen formatting tag names use this machinery; nested anchors/nobr,
paragraph/list/heading recovery and generic end-tag special/scope boundaries are
covered. Table foster placement and template/cell/caption/object markers interact
with the same list. Structural document/fragment dispatch remains separate.

Each list entry holds an immutable native snapshot of its original token name and
attributes. Script mutation of an element does not alter later reconstruction.
Attribute-order-independent Noah comparisons use sorted attribute indices and a
cached signature as a prefilter, followed by exact attribute comparison. Hashes
never authorize nodes or replace exact equality. At most three equal entries
remain after the last marker. Closed entries and EOF release snapshots rather
than retaining every token throughout a long, correctly closed document.

Reconstruction and adoption create/move nodes using existing native mutation,
quota, revision and policy hooks. They do not call page-provided constructors,
getters or cloning functions. Existing nodes, including prepared scripts, retain
identity; moving a script does not execute it again. Fragment/template scripts
stay inert. Native types, attributes and current refs remain authoritative for
AI actions even when page getters are overridden. The shared parser adds no file,
network or process authority.

| Native formatting accounting | Bound |
| --- | --- |
| Active entries, including markers | 512 |
| Retained original token estimate | 256 KiB |
| Reconstruction/adoption clones over parser lifetime | 1,024 |
| Formatting work credits | 4 Mi |
| Adoption outer iterations per call | 8 |

Original-token accounting includes a conservative attribute/index allowance;
it is not an allocator/RSS cap. Existing input256KiB, DOM4MiB, nodes8192,
depth128, tree-work and worker deadlines also apply. Quota rejection can leave a
partial whole document. Fragment staging remains atomic in Rust, while an actual
runtime quota is fatal for that document even if page JS catches the setter's
exception. A fresh document can recover.

The current [HTML parsing algorithm](https://html.spec.whatwg.org/multipage/parsing.html)
is the algorithm reference. The independently checked corpus is:

| Contract | Cases |
| --- | --- |
| Entire unmodified WPT tables01 | 19 |
| Entire unmodified WPT adoption01/adoption02, including div fragment | 22 |
| Entire unmodified WPT scripted_adoption01 | 1 |
| Owned document/fragment/original-token/marker/all-tag trees | 88 |

All130 native trees and independent Chrome159 trees match the exact expected
outputs over actual owned HTTP. The WPT revision is
`34606f66d07b707f636765459aa6a9cf2ec165c1`; original sources/error annotations,
format README, BSD notice, URLs and byte/hash/blob pins are retained in
[html-tree-tests.json](../build/html-tree-tests.json). No upstream parser or
runner is incorporated. The previous retained0.39 pair passes59/130 on this
same expanded corpus, including23/42 WPT cases; Chrome exits normally in both
runs. This is a correctness comparison, not a performance result.

Native Rust checks cover both parser paths, original-token mutation, independent
entry/token/clone/work quotas, atomic fragment rejection and closed-token reuse.
A deterministic4,000-input formatting/table/template/foreign smoke checks tree
invariants and bounded rejection in document and fragment paths. It is not
sustained fuzzing. Actual MCP adds27 checks for native authority, token mutation,
public constructor poisoning, stale refs, template/inert/CSP boundaries, script
identity, sessions and each quota with fresh-document recovery.

`python3 examples/html_formatting.py artifacts/rook` navigates an owned malformed
anchor page, selects the repaired native link, fills the malformed form and
clicks its submitter. Exact requests must be GET /, GET /form, POST /receipt with
`person=Rook`; the wrong-link URL must never be contacted. This functional
workflow does not add a comparative performance profile. Existing cold CLI,
two independent warm MCP, old/new A/B and native PNG profiles are rerun on the
whole pair and retain correctness/CPU/RSS/cleanup gates.

Still open: complete tokenizer/initial/head/body/frameset/doctype/quirks modes,
parser form-owner overrides, streaming write/reentrancy, all fragment contexts,
Sanitizer API, full HTML5/WebIDL/events/origins/frames, table/grid/positioning,
accessibility/desktop, broad WPT/Test262, sustained fuzz/sanitizers/independent
review, hard native CPU/RSS isolation, V8 heap sandbox and signed updates.
This checkpoint does not complete the browser goal or prove production security.
