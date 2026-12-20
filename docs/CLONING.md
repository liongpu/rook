# Native cloning and document ownership

Checkpoint0.61 retains the normal pair from the complete passing functional and measurement run. The full browser goal is active.

The implementation adds native `Node.cloneNode` for the existing seven native node kinds, including inactive HTML Document copies and proper inert template-owner documents. Rust copies ordered/namespaced attributes and tree state directly, without markup serialization, page getters or constructor calls. Input current value/dirty flag/checkedness/indeterminate and textarea raw value/dirty flag have explicit cloning rules. Selection, current option selection, custom validity, JS expandos/listeners and canvas context state are fresh. Script already-started/inert flags are retained; a new script clone has its own force-async state.

Native owner IDs are separate from parent links. Adoption rehomes descendants and template contents; batch resource failures restore owners, metadata and topology. A clone inside an inactive Document can have standard `isConnected=true` without membership in active document0. Cookie, form, script/resource preparation and AI action authority remain tied to the active document. Inactive document clones have no browsing context/window and are not new tabs or isolated browsing sessions.

The shared arena retains8192 nodes/depth128/4MiB cumulative DOM accounting. All inactive documents and clones count against that same active realm's limits. Document URL metadata is bounded4096 bytes. Native clone/adoption planning and aggregate form-state reads share4Mi lifetime work credits, with no public quota reset. Clone allocation is planned and charged before committing any copied nodes; template owners are allocated once per associated document. These are accounting bounds, not atomic native RSS/CPU or temporary-allocation caps. Existing worker guards, VM/IPC/body and independent mutation/select limits remain.

The implementation follows [DOM node cloning](https://dom.spec.whatwg.org/#concept-node-clone), [HTML script/template rules](https://html.spec.whatwg.org/multipage/scripting.html), [input cloning](https://html.spec.whatwg.org/multipage/input.html), [textarea cloning](https://html.spec.whatwg.org/multipage/form-elements.html), and [platform selection direction](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#concept-textarea/input-selection-direction). Installed Firefox differences are explicit: collapsed selection direction, nondirty shallow textarea raw value, radio checkedness, template-owner URL/adoption, and cloned Document readiness. No difference qualifies as a performance win.

## Current evidence and remaining gates

Eleven new DOM tests pass, including a512-case deterministic malformed HTML structural/adoption smoke and namespace/data/control/template/Document semantics, clone node/string bounds, cancelled checkbox indeterminate restoration and batch-owner rollback. The first full59-case corpus discovery has59/59 Rook and59/59 Chrome expected outputs, with177 clean browser/profile shutdowns. Three additional Firefox reference outputs were retained before adding explicit variants, with standard expectations unchanged. The second discovery run has177/177 declared outputs and177 clean shutdowns; standard matches Rook59/Chrome59/Firefox53. The final qualifying run also matches all177 declared outputs with177 clean profile closures.

The authority discovery caught an actual `/forbidden-image` request: the old image scanner supported detached active-document images but assumed one node document. It now checks native owner-document0, preserving detached active images while excluding inactive owners. The corrected authority discovery passes36 checks and all four independent fatal quotas/fresh-navigation recoveries, including an affirmative detached-image HTTP/decode control. Late classic/ordered/module replies cannot execute after moving into an inactive document; already-started TLA continues with its original realm/Fetch authority. A later attempt failed closed at initial navigation with the resource guard's identity/counter error. Bounded Usage evidence then caught the same class of failure during the first qualifying resource-encoding run: stable birth,240us counter decrease and resetting footprint. Independent native exec probes reproduce the decrease. The candidate now uses a bounded private pre-input bootstrap barrier and permanent conservative CPU credit only in that trusted phase; post-seal decreases and birth changes remain fail-closed. See [PROCESS-RESOURCES.md](PROCESS-RESOURCES.md). The original failure without raw values cannot be attributed to an exact transition; unrelated historical diagnostics remain unresolved. All discovery/failed qualifying evidence is retained before the new freeze.

Public GET-only Rust Learn, Python Tutorial/native link click to Introduction and GNU GPL probes pass. Introduction now has4189 connected nodes; the cloneNode warning is gone. Native edge-decoration layout and blocked image MIME warnings remain. This is bounded reading/navigation proof, not broad compatibility.

The first full measurement was not promotable: all13770 reference workflows had
correct output, but nine Chrome profiles exited2 after a teardown watchdog.
Both raw runs and the full rejected measurement, logs, exact frozen pins and
changed input bytes are reconstructable from the retained diagnostic archive.
A targeted18-profile probe closed cleanly with either strategy; it did not
reproduce or identify the Chromium watchdog cause. The revised helper explicitly
acknowledges context disposal, checks absence via CDP, and still requires a
natural exit0 and profile removal. It does not change GPU or sandbox flags.

Normal A/B and a separate instrumented diagnostic exposed the original synchronous
bootstrap wait delaying document Fetch. The revised guarded launch overlaps Fetch
while preserving the no-input/no-grant-before-seal rule. All353 Rust tests and
176 frozen commands pass on the revised source, including all177 clone outputs
and177 clean reference profile closures. The final benchmark qualification passed separately.

The shared `clone-live-native-state` workload preserves26 earlier expressions and
42 bodies. Cold CLI output is correct in35/35 trials on each engine; p50/p95 are
15.193/15.630ms in Rook and10.329/10.832ms in Obscura. Sampled tree RSS is
18.625MiB in Rook and22.359MiB in Obscura. The full cold comparison has16 shared
tasks and Rook lower p50 on one. See [cold results](BENCHMARKS.vi.md).

Both final Chrome/Firefox runs are complete:13770/13770 correct,162 clean
profiles, and54 confirmed Chrome context disposals. The rejected measurement's
[compressed evidence](../reports/latest/diagnostics/rook-0.61-measurement-rejected-chrome-teardown.tar.gz)
remains independently verifiable. See the [two-run metrics](REFERENCE-BROWSERS.md)
and [warm Obscura metrics](WARM-BENCHMARKS.vi.md). The0.60 capacity-log omission
was fixed in the new cleaner. After cleanup the exact pair,129 reports,9 visuals,
4 embedded slices and760 frozen inputs reverify;60 post-clean gates pass.

Attr/CDATA/XML documents, shadow/custom elements, full GlobalEventHandlers/WebIDL/DOM, actual canvas bitmap cloning, complete views/history/frames, independent review, sustained fuzzing, atomic/global resource limits, heap sandbox, desktop and signed updates remain outside current verified support. No production or browser-wide superiority claim.
