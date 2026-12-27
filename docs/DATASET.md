# Native dataset and bounded DOM capacity

Checkpoint0.60 implements HTML/SVG/MathML `dataset` and `DOMStringMap` on the original Rust attribute list. Reads stay live and `[SameObject]` identity is private to the realm. Rust performs ordered ASCII name conversion, namespace-aware writes/deletes and native revision changes. V8 named/indexed property callbacks implement legacy descriptors and coercion. A private thin Proxy orders string keys before symbols and preserves the setter receiver; public getters/prototypes cannot select native IDs or grant IO.

The contract follows [HTML dataset](https://html.spec.whatwg.org/multipage/dom.html#dom-dataset), [WebIDL legacy platform objects](https://webidl.spec.whatwg.org/#legacy-platform-objects), and [DOM attribute local names](https://dom.spec.whatwg.org/#valid-attribute-local-name). Installed Chrome/Firefox namespace, descriptor, enumeration and receiver differences remain explicit in `benchmarks/dataset.json`. Existing native UTF8 attribute storage replaces lone UTF16 surrogates; the corpus records this Rook limitation rather than claiming full standard parity. No performance comparison uses a reference difference.

## Resource and authority boundary

Per document:8192 dataset objects,65536 intercepted operations,4MiB key bytes,4Mi attribute visits and8MiB output. Coercion occurs without a native document borrow; fatal quotas retire the realm even if page script catches exceptions. Object and DOMException templates remain private and are dropped before the isolate. Data attributes cannot authorize resource fetches, change cookie/storage scope or escape another session. Native DOM revisions invalidate AI refs after idle mutations.

The node arena explicitly increases from4096 to8192. Supporting dataset lets Python documentation switcher scripts create222 additional legitimate select/option/text nodes; the old limit rejected the Introduction page. This is a measured capacity increase, not a free performance optimization. Exact8192-node fixtures exercise AI fill and dataset at node8191. One more node fails, the invalid realm cannot continue, and a fresh navigation recovers. HTML body256KiB, depth128, attributes128/element, select length/index4096 and variadic mutation4096 arguments and worker resource guards retain their independent limits. Broader temporary/native allocation and broker/global quotas remain open.

## Evidence and reproducibility

`check_dataset.py` executes61 fresh actual HTTP cases in each of Rook, Chrome and Firefox, preserving per-engine expected differences and natural profile cleanup. `check_dataset_isolation.py` covers27 authority/quota/ref/recovery gates and2048 deterministic malformed/canonical names. `check_dom_capacity.py` covers9 capacity/recovery gates. Its separate `--measure` mode records30 timing/CPU trials,5 full-tree RSS trials and5 serial batches of10 workflows for each of256/4096/8192 nodes. It is Rook-only cost accounting, not competing-browser performance evidence.

`dataset-live-native-view` adds one shared navigation/evaluate task; the original25 task expressions and41 required HTTP body pins are retained. All26 tasks participate in cold Obscura and two independent Chrome/Firefox runs. Unsupported or incorrect outputs never qualify as wins. See the sealed [validation](VALIDATION.md), [benchmark](BENCHMARKS.vi.md) and raw `reports/latest` evidence for observed values and failures.

The public Rust/Python/GNU smoke keeps script/layout/resource warnings, bounded text-prefix hashes and native Python link navigation. The current Python Introduction probe observes4147 connected nodes and root dataset access. These are observed on current mutable HTTPS content; no complete script/render/site parity is established. Full HTML/DOM/WebIDL, cross-document history, shadow DOM, sustained fuzz/audit, atomic hard RSS, heap sandbox, desktop and signed updates remain unfinished. The overall goal stays active.

## Arena in the current source

The arena has up to 16,384 slots. The dataset limit is independently set to
8,192 objects. Capacity checks use 256, 4,096, 8,192 and 16,384-node fixtures
and exercise AI fill at the final slot. Doctype and processing-instruction
data live outside the slot and count toward the document data budget. The
sealed 0.60 measurements below used the 8,192-slot arena.

## Sealed capacity costs

Each row has85 correct workflows,30 timing/CPU trials,5 separately sampled full-tree RSS trials and5 serial batches of10. Setup is excluded; all raw observations are retained. RSS sums the Rook broker and worker, excludes the common fixture/driver, can double-count shared pages and miss transient peaks; it is not a hard maximum. These are three Rook-only fixture sizes, not a controlled cross-browser comparison or isolated feature causality.

| Native nodes | p50 / p95 ms | Tree CPU ms | Sampled tree RSS MiB | Serial workflows/s |
| --- | --- | --- | --- | --- |
| 256 | 2.043 / 2.338 | 1.757 | 22.97 | 470.27 |
| 4096 | 4.304 / 4.962 | 4.104 | 26.06 | 216.97 |
| 8192 | 7.410 / 7.701 | 7.029 | 29.48 | 135.08 |

Three superseded functional attempts remain in validation diagnostics: an unintended select-bound coupling was fixed in native code; obsolete node-overflow fixtures were moved beyond8192; the reference verifier was updated for26/42 while retaining the prior25/41 contract. The final complete333/172 run has no failed attempts. This does not resolve historical startup/Chrome-helper diagnostic concerns carried from prior checkpoints.
