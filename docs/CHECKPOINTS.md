# Reproducing local checkpoint evidence

The commands are tracked in benchmarks/validation-commands.json. They can be
inspected from a fresh source checkout; no previous ignored report is needed to
reconstruct the functional command list. Python3.11+, the pinned benchmark Python
dependencies, supported macOS sandbox host and the pinned installed Chrome and
Firefox builds are required. See [REFERENCE-BROWSERS.md](REFERENCE-BROWSERS.md).
Font/image/encoding data/dependency notices are checked offline and all embedded TTF and original raster fixture bytes join
the frozen input set. Public GET-only live checks are explicit manifest commands.
Build/V8/Obscura preparation keeps the existing pinned manifests and TLS policy.

Prepare target/benchmark-env and benchmarks/requirements.txt, then run:

```sh
target/benchmark-env/bin/python scripts/checkpoint.py functional
target/benchmark-env/bin/python scripts/checkpoint.py measure
target/benchmark-env/bin/python scripts/checkpoint.py seal
target/benchmark-env/bin/python scripts/checkpoint.py clean
```

Functional runs fmt, locked release clippy/tests/build, a separate startup-profile
feature build with matching source hashes, and two independent groups
of owned helpers/oracles/examples. It freezes the source/harness/fixture/data set before these commands, journals checked return codes, then runs the new reference group and four public GET smoke commands sequentially.
Measurement requires the retained previous validated executable pair and report
for version A/B. It executes accounting/A-B/cold/two warm invocations/consolidation
and raster plus two complete Chrome/Firefox reference runs and consolidation
serially, checking frozen inputs and owned process exits between stages. No app
or measurement harness edits are allowed during retained runs.

Seal checks input/report/pair digests, actual graph captures, correctness and
per-metric eligibility; only then promotes the exact measured executable pair.
Incorrect baseline output is retained and excluded from comparisons. Cleanup
refuses active browser processes, removes recognized generated outputs, preserves
unknown paths, rechecks retained digests and runs the stdlib examples/table checks.
The script never marks the thread goal complete, signs a release or claims that
these owned checks replace full WPT/Test262/fuzz/audit/production gates.

After cleanup, refresh metric documentation from sealed reports, then review it
before committing a checkpoint:

```sh
python3 docs/refresh_reports.py --feature-doc BODY-PARSING.md --summary "Shared native Ruby recovery, inert frameset context fragments and complete body/context scripting-mode references."
```

This documentation-only generator verifies the retained pair and is separate from
the frozen application/harness/fixture inputs. The manifest/script is reproducibility
infrastructure, not evidence that every browser requirement has been implemented.

Checkpoint 0.23 retained a public DNS deadline failure after the other 57 commands
had emitted checked-success markers. The same frozen inputs/pair were verified,
and only the two public GET commands were rerun. functional-validation.json embeds
the original failure, all 57 actual markers/output tails and the resumption utility
source/digest, as well as the two actual retry return codes. This is a public smoke
retry, not timing-trial selection or a change to benchmark policy.

Checkpoint0.24 includes a tracked `functional_resume` phase. The journal pins the
exact input set, command manifest, version and executable pair. Resume rejects any
drift and reruns only commands without a checked success. Each public GET command
has at most two attempts per invocation; failures/timestamps/output tails are kept.
This retry policy never selects or removes performance trials. The retained SVG
and OS review PNG are digest-checked before and after cleanup; regeneration by the
post-clean example must reproduce the same SVG bytes. Notices/data checks use
explicit errors under Python `-O` as well as normal execution.

Checkpoint0.30 requires actual public HTTPS PNG/scroll success,31 owned SVG API
Chrome cases,45 SVG authority probes and the fourth Rook-only native PNG benchmark
profile. It preserves discovery failures and a formal stale CSS-table expectation
failure before a corrected full freeze/run. No performance trials are selected.
The full browser goal remains active.

Checkpoint0.36 requires195 release Cargo tests and98 helper/oracle/example
commands (55 core,40 oracles,3 public GET checks), with two new form-collection
reports. Frozen application/harness/data inputs remain unchanged during retained
measurement. A pre-measure functional run caught broad select_ dispatch routing
select_all to the new module; exact operation dispatch fixed that regression
before a complete rerun. Owned interruption/failure diagnostics are retained;
no measurements from that failed pair are promoted. Private constructor token
proof uses a disposable old realm and logs only type/nodeType, not the token.
The complete goal, sustained fuzz/audit and platform release gates remain open.

Checkpoint0.37 requires203 release Cargo tests and101 helper/oracle/example
commands (57 core,41 oracles,3 public GET checks). Storage reports cover actual
HTTP API/reference behavior and broker/session/origin/quota authority. The live
HTTPS workflow also checks native area persistence after navigation; the three
forged child storage modes join actual sandbox-check IPC probes. Existing frozen
A/B/cold/two warm/PNG gates still apply, without a storage-specific speed claim.

Checkpoint0.38 freezes the complete pinned ICANN/PRIVATE PSL source, MPL2 notice
and official CC0 corpus alongside generated-table build inputs. Offline pin
verification is part of build/functional/post-clean gates. Cookie correctness
and authority helpers plus the owned sign-in/API/logout example join the manifest;
public HTTPS cookie persistence joins the existing GET-only smoke. None adds an
eligible Obscura cookie performance profile or closes production gates.

Checkpoint0.39 includes the entire pinned WPT tables01 data/format/BSD notice in
frozen inputs and offline build/post-clean verification. The actual HTTP/Chrome
tree runner, parser authority checks and AI table-form example join the manifest.
All other functional and serial performance phases remain required; table parsing
does not create a new eligible Obscura layout/paint workload.

Checkpoint0.40 adds the entire pinned adoption01/adoption02/scripted_adoption01
WPT corpora and shared native document/fragment formatting. The expanded tree
oracle requires42 upstream +88 owned cases and normal Chrome exit. Formal gates
also include27 actual formatting authority/quota checks and an owned AI malformed
link/form POST example. See FORMATTING.md. Full goal remains active.

Checkpoint0.41 adds native parser form pointers, exceptional same-tree owners,
mutation/attribute resets and atomic owner repair reservations. Complete5 pinned
WPT sources run17 synchronous groups through an original reduced shim;27 owned
cases and16 actual native authority checks include AI POST. One Chrome159 template
fragment context difference is explicit. Current form named/indexed reads are
partial; past names/full legacy WebIDL and the complete browser/security/platform
requirements remain active. See [PARSER-FORMS.md](PARSER-FORMS.md).

Checkpoint0.42 adds native form past names with eager owner-change revocation,
readonly indexed/named property rules, typed name reflectors and live descendant
queries. Complete3 upstream sources execute20 native synchronous groups through
an original reduced shim; Chrome159 passes17 groups.39 owned cases and16 actual
authority/quota checks retain all reference differences, separate from eligible
benchmark outputs. Native alias/query accounting complements existing bounds;
full WebIDL/HTML5/shadow/frames/quirks and production/browser gates stay active.
See [FORM-NAMES.md](FORM-NAMES.md).

Checkpoint0.43 adds37 complete pinned WPT DOCTYPE trees and118 owned actual HTTP/
Chrome mode/type/mutation/selector/CSS contracts.17 native authority probes and a
legacy-mode AI POST example join246 Cargo tests and120 helper/oracle/example
commands. All existing frozen A/B/cold/two warm/PNG and cleanup gates apply.
No full quirks layout/HTML5/DOMImplementation or production claim.
See [DOCTYPES.md](DOCTYPES.md).

Checkpoint0.44 requires253 Rust tests and123 helper/oracle/example commands,
including87 shared tokenizer outputs from16 full pinned comment trees and71
owned HTTP/Chrome contracts.18 actual authority probes and a script-boundary AI
POST workflow join existing gates. A/B/cold/two warm/PNG inputs stay frozen.
Full HTML5/PI/encoding/lifecycle/production gates remain open; see TOKENIZER.md.

Checkpoint0.47 adds original bounded document charset selection, private DOM
metadata and legacy scalar form wire encoding using pinned Rust codecs. See
ENCODING.md.326 owned HTTP contracts cover all228 independent WHATWG labels;
324 outputs are shared with installed Chrome, with two duplicate-meta differences
explicit.40 actual scalar form captures,28 native policy/recovery probes and an
AI legacy HTTP POST accompany the full existing frozen gates. No full encoding,
HTML, hard process limits, sustained fuzz/audit or production claim.

Checkpoint0.48 reuses the pinned codec closure for classic/module/JSON/CSS/import
source bytes.141 complete owned HTTP resource graphs include one explicit
Chrome pending-child coalescing difference, with serialized and distinct-URL
controls shared.34 actual native MCP preparation/version/quota/policy/recovery
probes and the AI legacy-resource POST example accompany the whole frozen gate.
Strict correctness is the default; discovery-only previous-pair failures never
qualify as passing gates or performance samples. See RESOURCE-ENCODING.md.

Checkpoint 0.49 requires 289 Rust tests and 140 helper/oracle/example commands.
The pinned original Lodash source/license is verified offline;12 actual HTTP
outputs match Chrome and 9 native checks cover AI POST, bulk/cookie coexistence,
2MiB/8MiB boundaries and AI quota/fresh-document recovery. See SCRIPT-STREAMING.md.

Checkpoint 0.50 requires 293 Rust tests and 141 helper/oracle/example commands.
It adds 21 actual snapshot hydration/authority checks and requires a unique exact
embedded image (256B..4MiB), compatible/rehashable startup, private binding and
simultaneously live snapshot/source/bare native worlds. Same-image caches and
fresh Window proxy hydration are mandatory. See BOOTSTRAP-SNAPSHOT.md.


Checkpoint 0.54 adds bounded native same-document History/Location with V8
structured state serialization and broker-authorized URL metadata commits.
The retained 50-case three-engine corpus exposes two Firefox getter-exception
differences; 40 native checks include six forged IPC modes, a deterministic
Reset FIFO drain, cookie/relative IO authority and idle stale-ref rejection.
301 Rust tests and 152 helper/oracle/example commands are required. All 23
previous reference tasks and their 39 dependency pins remain intact; one shared
History task extends the suite to 24 tasks/40 resources. Full cross-document
history, platform serialization, hard native quotas and production gates remain.
See [HISTORY.md](HISTORY.md).


Checkpoint0.55 requires306 Rust tests and156 functional commands. It
adds public Rust-backed URL component APIs, a private live SearchParams binding
and four explicit shared parser/API source corrections. The complete pinned URL
data cohort has987 parser/3 JS-surrogate/284 setter cases, plus36 owned API cases
and24 native authority/quota checks. Standard output and installed Chrome/Firefox
differences remain separate. No Rook expectation exceptions are introduced.

All24 preceding task contracts/40 HTTP body pins remain intact; one URL route task
extends the reference workload to25 tasks/41 resources. Two independent runs retain12,750 correct workflows; pair/source hashes, cleanup
and four startup slices are sealed.51 post-clean checks pass; cold Obscura still
has0/15 lower Rook p50 and warm latency is stable on4/6 shared profiles. Native hard limits, full WPT/URL/IDNA/SPA/history and
production gates remain open. See [URL.md](URL.md).

The startup-profile helper checks180 owned phase traces/outputs separately from
all qualifying measurements and requires trace bytes absent from the normal pair.
Its temporary feature binaries are not promoted. Archived startup research joins
the frozen input set; the native activation prototype remains unlinked. See
[STARTUP-PROFILE.md](STARTUP-PROFILE.md) for the boundary/cost tradeoff and limits.

Native process-budget gates0.57 require the macOS public SDK/Clang for an independent
C ABI and direct-fork check. The actual worker CPU/memory cases use default limits
and run outside V8 with no pending RPC, with independent waited CPU accounting.
A real HTTP page's idle ArrayBuffer case checks stale refs, isolated state and
retired IO. The normal packaged resource-check also runs after build cleanup.
These are sampled per-worker budgets; hard kernel/global isolation is still open.

Finite wake gates0.58 require the public SDK/Clang for independent kevent64
ABI/constants and native notification/cancel/timer checks under the worker policy.
Actual HTTP agent cases check timer wakes, stale refs,128 descriptor-stable waits,
Fetch delivery, timeout recovery and another session. The precise_wait example
and offline source verifier also run from the packaged pair after cleanup.
No priority/global timer setting or background polling change is permitted;
energy, release backends, sustained fuzz/audit and hard resource gates stay open.

Checkpoint0.59 adds slow-document finite-Wait regression and public documentation
reading/click gates. See [LOADING-WAIT.md](LOADING-WAIT.md). Historical0.58
startup/Chrome teardown failures remain unresolved diagnostics, even if the new
qualifying run passes. No resource limits are increased to admit larger sites.

Checkpoint0.60 adds `check_dataset.py` (61 fresh cases/engine),
`check_dataset_isolation.py` (27 gates/2048 names), `check_dom_capacity.py`
(9 boundary/recovery gates), and dataset/capacity examples. Measurement includes
separate Rook-only256/4096/8192-node CPU/RSS/serial throughput tracks. The shared
cold/reference task contract now has26 tasks/42 bodies, preserving all25 task
expressions/41 bodies from0.59. Explicit installed reference quirks and the
existing native lone-surrogate limitation remain in the corpus and evidence.

For the frozen0.60 harness, the cleaner leaves the newly added owned
`target/dataset-capacity-measure.log` as an unknown path. The checkpoint records
its exact39-byte output/hash in `supplemental_generated_log_cleanup` before
unlinking only that known file and removing the empty target directory. The
measured harness is preserved unchanged; update its allowlist before the next
checkpoint freeze. Final inventory is9587 generated files/3751961437 logical
bytes removed, no unknown paths;59 post-clean gates and184 Python AST sources.


Checkpoint0.61 adds native clone/adoption and three-engine clone references,
36 authority checks, four fatal quota recoveries, and a512-case deterministic
structural smoke. The private native bootstrap seal and concurrent guarded Fetch
join the existing resource gates;38 actual bootstrap/startup cases verify the
boundary.353 Rust tests,176 formal commands and760 frozen inputs pass. The rejected
full measurement with nine Chrome watchdog exits is retained as a verified
compressed diagnostic archive; it is not one of the accepted runs. Two new
complete runs require acknowledged closure of Chrome contexts outside timing,
natural process exits, complete output/body checks and matching frozen inputs.
Cleanup removes10748 generated files/3964910951 logical bytes, leaves no unknown
paths, and verifies60 post-clean gates plus188 Python AST sources.
