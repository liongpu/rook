# Native DOM mutation checkpoint 0.9

ParentNode prepend/append/replaceChildren and ChildNode before/after/replaceWith/
remove run native Rust tree algorithms. Node.replaceChild shares their validation.
Text and Comment now wrap native character-data nodes through CharacterData,
with data/length and public constructors; createComment is also available.

## Boundaries and ordering

JS wrappers check private node brands and convert all Node-or-DOMString arguments
before calling Rust. They do not consult overridden parent/sibling getters,
appendChild, createTextNode, instanceof or page JSON/array hooks. Required
arguments, Symbol conversion, family-specific method brands and unscopables have
owned cases. Parent methods live on Document/Element/DocumentFragment; child
methods live on Element/CharacterData, rather than the base Node prototype.

Rust computes viable sibling anchors before conversion, handles duplicate/self
arguments and fragment moves, and validates document replacement excluding removed
children. All strings are allocated before any conversion moves. The final batch
is connected before scripts are queued, preserving later-node visibility and
script order. Inert script flags survive moves. Connected inserted roots go
through conservative CSP enforcement before script preparation.

Appending or prepending one existing node (including a fragment) uses native
insertion directly. Validation and repair reservations finish before detachment.
Operations that can mutate during conversion or replacement use a per-call
journal of touched parent/child links. A Rust node/depth/allocation quota fault restores topology,
new allocations, cumulative string credit and revision. The runtime invalidates
the realm even if page JS tries to catch the quota fault. Ordinary DOM hierarchy
errors retain conversion effects as prescribed by the
[DOM mutation algorithms](https://dom.spec.whatwg.org/#converting-nodes-into-a-node).
JS argument conversion can have its own reentrant side effects before native
execution; those effects are not undone. Script-queue limits after connection
remain separate fatal realm limits, not a transaction across arbitrary page JS.

## Output evidence and declared reference differences

The owned corpus retains standard expected outputs and actual outputs separately.
Chrome comparison uses fresh profiles, normal sandbox and exact code hashes,
without the user's profile. The oracle appends its marker to a recovered root
only after capturing the result, so document-root replacement/clearing can be
observed without depending on an old document.body.

Four current cases expose differences: Chrome 159 leaves different parents/
removal state on errors, and its Document.replaceChildren still rejects replacing
an existing root. Current Blink source describes a virtual-fragment optimization
with observable conversion differences; the installed binary observations alone
do not establish its exact internal source revision.
Rook follows the current DOM Standard for these cases. Chromium explicitly
[documents its observable conversion differences](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/core/dom/node.cc)
and references [DOM issue 1313](https://github.com/whatwg/dom/issues/1313).
Document replacement is covered by
[WPT change e3cad700](https://chromium.googlesource.com/external/github.com/web-platform-tests/wpt/+/e3cad70090774540f1e8ee0137b3d1310a86dd8b%5E%21/)
and [DOM issue 1045](https://github.com/whatwg/dom/issues/1045).
These observations are not evidence that either engine passes full WPT.

The corpus records explicit Chrome reference expectations for those four cases,
with notes and matches_standard_expected on every row. Passing an engine's
recorded reference does not mean its output matches the standard expectation or
Rook. Shared-output counts are reported separately; no benchmark uses a declared
divergent case to claim a speed win.

## MutationObserver

Rust records child list, attribute and character data changes at the native
edit boundary. Fragment insertion and replacement produce grouped records with
sibling references. Resource rollback restores queued records and transient
registrations with the DOM. `subtree` follows DOM parents, including temporary
registrations on removed branches until notification. Declarative shadow
parser markers and shadow contents stay outside the enclosing document's records.

V8 delivers callbacks through its microtask queue. Each observer drains a
snapshot of its records just before its callback. `takeRecords()` drains records
synchronously. `disconnect()` clears records and removes registrations. A new
realm starts with empty observer state. Rook bounds a realm to 512 observer
creations, 256 registrations, 1,024 transient registrations and 192 KiB of
accounted queued data. The matching work and microtask limits also apply.
Overflow invalidates the affected realm. [DOM Standard](https://dom.spec.whatwg.org/#mutation-observers).

The fixture checks parser writes, callback order, exceptions, detached branches,
record identity, option validation, selector waits and a real click. Scope still
includes work on `slotchange` ordering, cross-frame scheduling and full
CharacterData/WebIDL parity. Unpaired UTF-16 strings share the native DOM
limitation below.

The pinned Chrome and Firefox builds matched the fixture's 17 recorded outcomes.
The native MCP workflow waited for a timer-driven observer callback, clicked the
revealed button and extracted `Approved stock`. The queue limit test also kept a
second session usable and verified recovery through navigation. Rook and Obscura
v0.2.9 both extracted `keyword.iskeyword(s)` after the same local DOM update on
the public Python documentation. At that checkpoint, scripted `pathlib` navigation reached
HTTP 200 and exceeded its execution deadline before the document completed.
[Python keyword documentation](https://docs.python.org/3/library/keyword.html#keyword.iskeyword).

The benchmark serves identical HTML and checks the ordered inventory receipt
after each warm MCP navigation. At 195 entries, both engines completed 86 of
86 workflows per run in four runs. Rook's p50 was 6.91–8.66 ms and Obscura's
was 7.42–9.36 ms. Rook's p95 was lower in two runs and higher in two. Rook's
sampled process-tree RSS was 4.45–5.16 MiB higher. Direct attribute edits on
195 entries had p50 of 6.32–6.33 ms on this Rook build and 6.29–6.34 ms on the
previous build. The raw runs and `reports/mutation-observer/summary.json`
retain CPU, throughput, error counts and test settings.

```sh
target/benchmark-env/bin/python scripts/check_mutation_observer.py target/mutation-observer-strict/release/rook --output reports/mutation-observer/reference-final.json
target/benchmark-env/bin/python scripts/benchmark_relational_selectors.py --rook target/mutation-observer-strict/release/rook --profile observer --output reports/mutation-observer/benchmark-forward.json
```

### Scripted pathlib regression

The opt-in probe loads the [Python pathlib documentation](https://docs.python.org/3/library/pathlib.html)
in three isolated sessions with scripting on, off and on. In each scripted
session it installs a local attribute observer, triggers a timer, waits for a
revealed result and compares the extracted text with the original Path heading.
It also checks document height, Copy buttons and optionally a decoded PNG.
The public document and its subresources can change. A valid frame does not
establish pixel parity. Keep the raw failures alongside successful runs.

```sh
B=target/pathlib-strict/release/rook
R=reports/pathlib-deadline
target/benchmark-env/bin/python -B scripts/check_live_pathlib.py "$B" --paint --output "$R/pathlib-recheck.json"
target/benchmark-env/bin/python -B scripts/check_layout_cascade.py "$B" --output "$R/cascade-recheck.json"
target/benchmark-env/bin/python -B scripts/benchmark_layout_references.py --rook "$B" --output "$R/references-recheck.json"
```

The cascade fixture compares the first layout, inherited properties and
computed CSS. Only compare timings when output and HTTP checks pass. The
inventory fixtures separate direct attribute reads from observer delivery.
The reference driver reports eligibility separately for latency, whole-tree
CPU, sampled tree RSS and serial throughput.

## Scroll reads before and after a DOM edit

For unscrolled documents with at least 4,096 arena nodes and no current full
scene, a scroll property read can request boxes and overflow alone. A DOM
revision invalidates both. Layout rematches selectors and rebuilds wrapping and geometry.
Scroll measurements may retain text widths, glyph counts and a bounded set
of computed styles in the same document. One subsequent measurement can
reuse styles when the ordered sheets and their context are identical.
Keys include the tag, hidden state, inline declarations, matching rule
ordinals (including gaps for unmatched selectors), canonical parent style
and root font. A changed sheet or environment invalidates the set.
Node assignments, generated pseudo entries and table row and cell keys
are discarded between measurements. Entries over the 5 MiB retention
threshold are discarded as a group. Within a layout, generated styles
that read attributes after variable substitution bypass sharing.

Shaping keys include exact text, size and font options. Runs
with custom features bypass cross-edit reuse. Replacing the document or
upgrading to paint, hit testing or scrolling drops the measurement cache.

For this projection, each node accumulates its own fragment bounds in layout
order before descendant overflow propagates up the tree. The array spans the
actual arena and any reserved offsets needed for generated content. Its
capacity is included in scene memory accounting.

HTML resource resolution skips the known base-free prefix of the node arena.
Element names and namespaces are immutable after creation. A rollback that
truncates the arena clears the prefix. As soon as a base element exists,
attribute lookup consults current tree order, including after reparenting,
removal and fragment replacement.

Layout keeps one set of resolved fixed pixel edges and font metrics per
interned style. Percentage and calculated edges still use the current containing
block. The whitespace pass attaches a span to the whole collapsed node run.
It preserves ownership of a pending space at node boundaries. Compact runs
retain signed font units and multiply by scale in the original glyph order.
Unrepresentable advances fall back to normal measurement.

The short line-break FIFO still charges a complete span on each miss, even
when compact widths survive the edit. Its eight slots retain their existing
reservation. The other advances use up to 144 KiB. Compact break runs share
the 256 KiB metrics allowance with normal shaped entries. All builds count
toward the per-document 128 rebuild and 16 MiB cumulative shaping limits.
The page still has a cumulative 250 ms execution deadline.

Run the live probe separately. For deterministic replay the load checker
verifies asset hashes against `benchmarks/pathlib-replay.json` and serves them
on a single permitted loopback origin. Supply `--assets DIRECTORY` for local
files or opt into downloads with `--fetch`. The default is zero load helpers.
Choose a count no higher than the number of logical CPUs.

```sh
target/benchmark-env/bin/python -B scripts/check_pathlib_load.py "$B" --fetch --load 12 --output "$R/stress-12.json"
```

Each of 17 fresh brokers runs four isolated sessions. Two read the height
before and after insertion of 83 Copy buttons. Another runs analytics, and
one makes a single geometry read. Each navigation reports elapsed time and
process-tree CPU. Network and broker time are included, so comparing that
elapsed time directly with the page execution deadline is invalid. A failed
session counts as a failure even if the next session recovers.

### Compare an unpacked preview with the raw pair

Verify the archive checksum, code signature and both executable digests from
the package report before running page code. Set SIGNED to the unpacked
`Rook.app/Contents/MacOS/rook` path and ASSETS to the pinned fixture directory.
Use new output names on each run. Both brokers stay open for a batch. Each
page gets its own session, and the first broker alternates by batch and page.
Each batch gets a new set of bounded CPU helpers. This experiment is separate
from the single-engine check. It records failures without retrying and exits
nonzero on any missed deadline, semantic mismatch, missing sample, incomplete
cleanup or input drift.

```sh
target/benchmark-env/bin/python -B scripts/check_pathlib_pair.py "$B" "$SIGNED" --assets "$ASSETS" --load 14 --output "$R/pair-14.json"
target/benchmark-env/bin/python -B scripts/check_pathlib_pair.py "$B" "$SIGNED" --assets "$ASSETS" --load 12 --reverse --output "$R/pair-12.json"
```

## Remaining scope at the 0.9 checkpoint

Full HTML5/DocumentType, cross-document owner/adoption/import/clone semantics,
custom/shadow elements, MutationObserver/live collections and full CharacterData/
Text/WebIDL APIs remain pending. Native strings are UTF-8; arbitrary unpaired
UTF-16 surrogate handling is incomplete. SVG/MathML fragment parsing is available as a bounded 0.10 subset; see
[NAMESPACES.md](NAMESPACES.md). Temporary conversion fragments/text nodes consume the existing
4,096-node lifetime arena and 4 MiB cumulative string budget; no-op calls are not
an unbounded-lifetime browser policy. Hard native/ArrayBuffer/RSS/CPU controls,
production backends, sustained fuzz/sanitizers, WPT and independent review remain
full-goal gates.

```sh
python3 scripts/check_fragments.py artifacts/rook --chrome --corpus benchmarks/dom-mutations.json --skip-extra --output reports/latest/mutations-correctness.json
python3 scripts/check_mutations.py artifacts/rook
```
