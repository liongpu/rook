# Shared Ruby recovery and frameset fragment DOM: Rook 0.46

The original Rust formatting algorithm now processes rb/rtc starts by generating
implied end tags when ruby is in scope. rt/rp use the rtc exception. These starts
do not reconstruct active formatting prematurely. Document and fragment parsing
use the same algorithm and native namespace/scope barriers, including table cells
and SVG integration points. This corrects sibling placement and preserves parser
form ownership; it does not implement Ruby annotation layout or paint.

A fragment with a native HTML frameset context now applies the frameset token
rules to its fake root. An end frameset token cannot close that root. Nested
frameset/frame DOM nodes, raw noframes, comments, PI and ASCII whitespace are
handled explicitly; other tokens cannot create ghost controls there. Foreign
frameset-named elements continue through the namespace parser. These nodes create
no browsing contexts, frame downloads, child scripts or frame rendering.

All existing input/DOM/node/depth/work/IPC/V8 limits remain. Fragment construction
stays in a detached staging arena until preflight/commit, and quota failure keeps
the prior DOM/revision. No new IO or unsafe bridge was added. MCP checks verify
that depth/node errors cannot be hidden by a page catch and that a fresh realm
recovers. Complete fragment/document convergence and full HTML5 remain open.

## Source and runner scope

Twelve entire unmodified WPT sources at34606f66d07b707f636765459aa6a9cf2ec165c1
are retained under the existing BSD notice. build/body-tests.json pins every byte,
SHA256 and Git blob; scripts/verify_html_tree_tests.py checks them offline.

| Source | Cases |
| --- | --- |
| inbody01 | 4 |
| blocks | 48 |
| ruby | 21 |
| noscript01 | 18 |
| tests2 | 63 |
| tests3 | 24 |
| tests4 | 9 |
| tests5 | 17 |
| tests6 | 52 |
| tests7 | 34 |
| tests8 | 10 |
| tests9 | 27 |

These327 source cases are tested in every requested scripting mode: when no mode
is selected, both run, for634 settings total. There are46 fragment settings.
For a fragment, the owned HTTP fixture serves a base standards document; each
engine creates the actual HTML/SVG/MathML context and parses the original source
through innerHTML, then dumps its fragment root. Document cases serve the source
as the HTTP document. CR/CRLF reach the parser unchanged. Explicit script flags
are applied to native sessions and Chrome before navigation.

The original test reader preserves descriptions separately from expected trees.
A description preceding the next data record must not be appended to the previous
expected output. The native and JavaScript dumpers distinguish literal xlink:href
from namespaced xlink href, and use UTF16 ordering of serialized attribute names.
The JavaScript dumper covers the known parser-produced XLink/XML/XMLNS prefixes;
it is not a general Attr/NamedNodeMap implementation. Parse-error annotations are
retained, not checked as an error-location API.

scripts/check_tree_corpus.py has independent regressions for source/mode/context
counts, initial/intervening descriptions, exact CR bytes and SVG context case.
It runs under Python -O as well as normally. Raw WPT data is never edited to fit
an implementation. Upstream parser/runner code is not incorporated or executed.

## Observed evidence

All634 native/Chrome settings match the upstream trees.31 owned HTTP cases add
Ruby formatting reconstruction/scope/form owners, frameset contexts/raw tokens,
namespace identity and direct raw-text fragment semantics. All665 outputs are
shared, with no new quota rejection or declared Chrome difference in this report.
The previous0.45 binary passes600/634 on the upstream settings with the corrected
reader; that diagnostic is correctness progress, not a speed comparison.

Eighteen actual MCP probes cover parser form owners, semantic controls/stale refs,
connected unsupported frame src/raw/PI no-IO, foreign namespace, independent
scripting sessions, inserted CSP, poisoned public getters and depth/node recovery.
Native tests also require successful completion and consistent links for8000
small deterministic malformed document/fragment parses, plus atomic rollback.
This is bounded regression smoke, not sustained fuzz/sanitizer or audit proof.

examples/body.py is an actual HTTP AI workflow. AI navigates, fills and activates
a native form, then extracts the receipt. A page submit guard requires both Ruby
sibling recovery and the new inert frameset fragment behavior. The fixture must
capture exactly the document GET and person=Rook&go=yes POST. It is semantic DOM
proof, not Ruby rendering or frame-context proof.

```sh
python3 -O scripts/check_tree_corpus.py
python3 scripts/check_doctype.py target/release/rook --manifest build/body-tests.json --corpus benchmarks/body.json --output reports/latest/body-correctness.json
python3 scripts/check_body_isolation.py target/release/rook
python3 examples/body.py target/release/rook
```

The checkpoint requires264 release Rust tests and130 integration/helper/oracle/
example commands, then reruns existing cold, two warm, previous-version A/B and
native PNG benchmarks on the frozen pair. Feature correctness is not an automatic
performance win. See [VALIDATION.md](VALIDATION.md) and
[WARM-BENCHMARKS.vi.md](WARM-BENCHMARKS.vi.md).

The algorithm references are [HTML in-body parsing](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inbody)
and [HTML fragment parsing](https://html.spec.whatwg.org/multipage/parsing.html#parsing-html-fragments),
checked16 December2026; the original WPT format README is pinned alongside the
data. Full body/fragment/encoding/WebIDL/lifecycle/layout/platform compatibility,
real frame contexts, hard native CPU/RSS, sustained fuzz and independent audit,
V8 heap sandbox, signing/updates and the full browser goal remain open.
