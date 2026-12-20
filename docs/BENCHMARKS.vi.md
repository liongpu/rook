# Cold CLI: Rook 0.61.0 và Obscura v0.2.9

Same owned HTTP tasks,30 timing/CPU and5 separate sampled full-process-tree memory trials per engine/task. Correct common output and accounting precede comparison. Sandbox/isolation architectures differ; host is not isolated. Incorrect outputs remain diagnostic.

| Task | Đúng Rook / Obscura | p50 R/O ms | p95 R/O ms |
| --- | --- | --- | --- |
| static-extract | 35/35 / 35/35 | 16.05 / 10.12 | 17.71 / 11.27 |
| inline-dom | 35/35 / 35/35 | 16.27 / 10.68 | 17.24 / 11.81 |
| create-query-150-nodes | 35/35 / 35/35 | 17.01 / 11.80 | 17.76 / 12.49 |
| fill-click-events | 35/35 / 35/35 | 16.47 / 10.81 | 17.25 / 11.79 |
| external-blocking-defer | 35/35 / 0/35 | Không so | Không so |
| timers-fixed-settle | 35/35 / 35/35 | 1036.30 / 1029.03 | 1041.36 / 1032.06 |
| async-document-load | 35/35 / 35/35 | 17.68 / 11.57 | 23.00 / 15.95 |
| dynamic-inline-ordered | 35/35 / 35/35 | 15.81 / 16.20 | 17.00 / 16.94 |
| fetch-json-dom | 35/35 / 35/35 | 1038.64 / 1030.16 | 1041.93 / 1032.43 |
| fragment-insertion | 35/35 / 35/35 | 15.38 / 10.82 | 18.44 / 13.82 |
| template-fragment-move | 35/35 / 35/35 | 15.73 / 10.41 | 16.57 / 11.36 |
| variadic-dom-mutations | 35/35 / 35/35 | 16.13 / 11.12 | 17.22 / 11.91 |
| svg-mathml-namespaces | 35/35 / 35/35 | 15.12 / 10.19 | 15.97 / 10.88 |
| html-character-references | 35/35 / 35/35 | 16.54 / 10.85 | 18.52 / 12.26 |
| module-graph-live-bindings | 35/35 / 35/35 | 18.21 / 11.73 | 19.59 / 13.66 |
| import-map-json-dom | 35/35 / 0/35 | Không so | Không so |
| css-cascade-dom | 35/35 / 0/35 | Không so | Không so |
| external-css-import-dom | 35/35 / 0/35 | Không so | Không so |
| font-shorthand-dom | 35/35 / 0/35 | Không so | Không so |
| normal-flow-geometry | 35/35 / 0/35 | Không so | Không so |
| atomic-inline-geometry | 35/35 / 0/35 | Không so | Không so |
| flex-geometry | 35/35 / 0/35 | Không so | Không so |
| image-intrinsic-geometry | 35/35 / 0/35 | Không so | Không so |
| history-route-dom | 35/35 / 0/35 | Không so | Không so |
| url-route-dom | 35/35 / 35/35 | 16.74 / 11.61 | 18.05 / 12.53 |
| dataset-live-native-view | 35/35 / 0/35 | Không so | Không so |
| clone-live-native-state | 35/35 / 35/35 | 15.19 / 10.33 | 15.63 / 10.83 |

16 shared tasks; Rook p50 faster on 1/16. No overall browser win.

| Shared task | Waited-tree CPU R/O ms | Sampled tree RSS R/O MiB |
| --- | --- | --- |
| static-extract | 14.12 / 8.18 | 17.80 / 21.66 |
| inline-dom | 14.35 / 8.48 | 18.34 / 21.28 |
| create-query-150-nodes | 15.91 / 10.78 | 23.92 / 25.59 |
| fill-click-events | 14.70 / 8.78 | 19.52 / 21.72 |
| timers-fixed-settle | 34.62 / 21.37 | 19.92 / 21.95 |
| async-document-load | 15.21 / 8.93 | 19.83 / 21.34 |
| dynamic-inline-ordered | 14.12 / 9.20 | 20.27 / 22.36 |
| fetch-json-dom | 37.67 / 21.86 | 21.00 / 22.78 |
| fragment-insertion | 13.79 / 8.90 | 19.66 / 22.53 |
| template-fragment-move | 13.95 / 8.39 | 19.97 / 21.48 |
| variadic-dom-mutations | 14.17 / 8.98 | 19.56 / 21.77 |
| svg-mathml-namespaces | 13.45 / 8.26 | 19.25 / 22.41 |
| html-character-references | 14.47 / 8.62 | 17.19 / 21.59 |
| module-graph-live-bindings | 15.59 / 8.75 | 20.16 / 21.67 |
| url-route-dom | 14.87 / 9.36 | 20.92 / 22.38 |
| clone-live-native-state | 13.56 / 8.27 | 18.62 / 22.36 |

Version A/B 0.60.0 -> 0.61.0 is separate from Obscura. Equal outputs,5 cold tasks x30 each engine and2 serial warm AI mutation/read profiles x3,000 operations each engine.

| A/B cold task | p50 old/new ms | p95 old/new ms |
| --- | --- | --- |
| static-extract | 15.80 / 15.95 | 16.66 / 16.95 |
| inline-dom | 14.97 / 15.22 | 15.34 / 15.77 |
| create-query-150-nodes | 17.74 / 18.06 | 18.98 / 18.83 |
| fill-click-events | 15.66 / 16.07 | 17.19 / 17.28 |
| dynamic-inline-ordered | 16.34 / 16.67 | 18.47 / 18.40 |

| A/B warm profile | p50 old/new roundtrip ms | p95 old/new roundtrip ms |
| --- | --- | --- |
| text-replace | 0.0718 / 0.0750 | 0.0911 / 0.0943 |
| text-append | 0.0848 / 0.0883 | 0.1076 / 0.1152 |

Fresh realm in reused worker,30 per version: p50 1.085750 -> 1.093458ms; p95 1.173662 -> 1.309871ms. Not an isolated feature causal measurement.

All outputs/errors, CPU boundary checks, tree coverage and pins: browser-benchmark.json/reuse-ab.json. Sampled RSS is not exact peak/PSS; transient peaks/helpers can be missed and shared pages double-counted. Fixed1000ms timer/Fetch settle is equal but masks overhead. Cold, warm and rendering remain separate.
