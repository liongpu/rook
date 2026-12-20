# Chrome and Firefox automation references

Checkpoint0.61 adds native cloning and document ownership. The complete browser
goal remains active. These measurements cover a scoped automation contract.

## Shared contract

All26 previous task expressions and42 HTTP body pins are retained. The appended
`clone-live-native-state` task exercises a native clone from the same actual HTTP
fixture, including current input state, original attributes and independent
node identity. The resource graph contains27 tasks/43 bodies. Every output
checks actual1280x720 viewport, 1dppx and light media preference. The original
fixed1000ms settle stays on both declared timer/Fetch cases.

The first complete measurement was rejected because nine Chrome launches exited2
on teardown. The raw reports and frozen input evidence remain in the rejected
measurement archive. The final helper explicitly disposes its created Chrome
context, confirms absence via CDP, then requires natural exit0/profile removal.
All54 measured Chrome context teardowns meet those gates in the two final runs.
GPU/sandbox launch flags and sampled workflows are unchanged by the cleanup
sequence. The earlier Chrome watchdog cause remains unresolved.

Each workflow navigates to a fresh document and evaluates the same JSON wrapper
around the original expression. Evaluation is synchronous on all engines, with
no promise awaiting. This is a **navigation/evaluate automation contract**.
The existing Obscura suite separately exercises native AI snapshots, refs,
click/fill, keyboard, POST and other workflows.

| Engine | Public control boundary | Profile/state |
| --- | --- | --- |
| Rook | MCP stdio, full native snapshots and metadata retained | New session/OS worker per task; fresh isolate/host per navigation |
| Chrome 159.0.8154.59 | CDP inherited pipe | Fresh temporary profile and browser context per task |
| Firefox 162.0, build 20261202184225 | Native WebDriver BiDi loopback WebSocket | Fresh temporary profile and tab per task |

The table records the engines used for the full checkpoint 0.61 measurements.
The current reference manifest pins Chrome 159.0.8154.108 and Firefox 162.0.1,
build 20261214154921, for new runs. The Chrome pin was refreshed after verifying
the installed app's Google Developer ID signature. Historical benchmark
summaries read versions and Firefox build IDs from their own runtime metadata.
The smoke harness rejected an earlier run when the installed Firefox changed
during measurement. Its partial report is retained separately.

The configured browser implementation costs differ. Rook's extra snapshots,
different JSON envelopes, Chrome's new-loader/complete-state polling and Firefox's
native complete-navigation wait all remain inside the measured public API work.
RPC counts and JSON payload bytes are retained. WebSocket framing bytes are
excluded; MCP/CDP delimiters are included. This is not equal wire work or a raw
JavaScript engine microbenchmark.

Mature browsers retain their default rendering, history and site-isolation work.
Only the stated task outputs/configuration are equivalent. Matching particular
geometry reads does not establish font, pixel, full layout, browser or security
parity. These measurements cannot support a browser-wide replacement claim.

## Actual network work

Every fixture response has `Cache-Control: no-store`. The complete application
dependency graph is pinned in `benchmarks/reference-task-resources.json`:
25 documents and 16 resources, 41 unique files. Before/after each workflow, the
server verifies that all required paths transferred a successful HTTP 200 body
with the expected byte count and SHA-256. A cached/failed/missing body cannot
authorize a performance comparison even if the visible output happens to match.

Extra native requests, including favicon and Firefox duplicate CSS transfers,
are retained. They are not suppressed or subtracted from measured costs. The
contract requires the same application source and required work; it does not
pretend each engine performs an identical internal fetch/render graph.

## Independent measurement tracks

Each task/engine starts fresh browser processes/profile, performs one recorded
untimed warmup, then runs 30 timing trials, 5 separate RSS trials and 5 serial
batches of 10 fresh-document workflows. That is 6375 measured workflows per full
run across 25 tasks and 3 engines. Two complete independent runs are retained
separately, including every outlier/failure. Results are neither pooled nor
selected. Setup/startup is excluded from these warm workflow measurements.

Timing includes public protocol calls, original fixed settle and output checks.
CPU observation and RSS polling are outside the latency timer; throughput has
neither CPU nor RSS polling and includes normal serial driver/validation cost.
No concurrent throughput, internet latency or cold startup claim follows.

CPU uses Darwin `proc_pid_rusage` flavor 4, adding own CPU and waited-child CPU
across all live descendants. Mach ticks are converted with the host timebase;
they are not assumed to be nanoseconds. Stable inventories, identities and
child-counter bracketing reject observed exit/reap/PID races. Independent owned
child/grandchild probes match `wait4`, including fully transient children that
exist between identical boundary PID inventories. The original Obscura warm
suite also uses these inclusive counters, retaining its conservative matching
endpoint process sets.

CPU observations span finite collection windows and can include async work.
They are not atomic and do not prove accounting for escaped/unreaped helpers or
hard CPU quotas. RSS continually discovers descendants beyond the expected
minimum, sums their RSS and can double-count shared pages or miss short peaks.
It is not PSS, physical footprint or a hard memory maximum.

## Ownership, pinning and gates

Both installed reference versions and eight critical executable/data components
are pinned in `benchmarks/reference-browsers.json`. These are benchmark identity
pins, not a complete signed-bundle/release attestation. The new benchmark-only
dependency is the exact universal pure-Python `websockets 17.4` wheel, with URL,
size/SHA and original license in `build/benchmark-websocket.json`. Installed
Python source is checked against wheel RECORD and fingerprinted before/after.
There is no new registry/native dependency or application unsafe bridge.
The protocol crate directly uses Rust `url`; its existing pinned2.5.9 source now
has four explicit shared parser/API patches. Original19 archive records and four
patched-file originals are retained; see [URL.md](URL.md).

Firefox launches with an owned profile, `--no-remote`, a system-assigned loopback
BiDi port and TLS certificate validation enabled. Nonfixture proxy routes are
blocked in that profile. Sandbox-disable environment settings are not inherited.
The client bounds source/frame/event counts and both write/read deadlines;
timeouts interrupt its owned socket without retrying the command. Firefox can
emit sandbox-extension warnings; stderr remains in evidence. Requested launch
settings are not an independent OS sandbox/security audit.

75 task/config outputs, three same-URL fresh-realm checks, 12 client-bound checks,
8 inclusive CPU probes and 16 measurement-decision gates are required. Wrong
output, missing required body, source drift, incomplete counts, failed warmup or
unclean shutdown cannot authorize a comparison. CPU/RSS coverage gaps exclude
the affected metric. Smoke reports are explicitly ineligible for formal claims.
Owned browser processes and temporary profiles must close after each task.

The original 0.53 functional pass had a native Chrome nonzero-exit/deadline failure and
a reference cleanup failure. The available DOM output matched its expectation;
the original cleanup log lacked process details. Isolated and controlled
concurrent followups both passed, so the exact external process cause remains
unproven. Failure logs now preserve exit/partial output/stderr and cleanup
identities. Known Firefox children get a bounded grace period after parent exit;
forced cleanup still fails the gate. The seven reference checks run after the
legacy core/oracle groups. No expectation, browser feature or oracle deadline was
relaxed. History and final validation are kept separately; no performance trial
was selected or discarded to obtain a favorable result.

The adapters use the documented [Firefox BiDi connection](https://developer.mozilla.org/en-US/docs/Web/WebDriver/How_to/Create_BiDi_connection)
and [WebDriver BiDi](https://www.w3.org/TR/webdriver-bidi/) model. The
[synchronous WebSocket API](https://websockets.readthedocs.io/en/stable/reference/sync/client.html)
is bounded by the owned adapter. See [validation](VALIDATION.md) and
the retained [raw reference runs](../reports/latest/reference-browser-benchmark.json).
Broader compatibility, production confinement, hard resource limits,
sustained fuzz/independent review, desktop packaging and signed updates remain.

## Recorded results

Two independent runs: **13770/13770 measured workflows correct**, 162 clean browser/profile shutdowns. Same 27 navigation/evaluate outputs, viewport and required HTTP bodies; original timer/Fetch settle retained. Counts below mean Rook better in both runs / tasks eligible in both runs. They do not establish full rendering, web compatibility, security equivalence or browser-wide superiority.

| Reference | p50 | p95 | CPU | Sampled RSS | Serial throughput |
| --- | --- | --- | --- | --- | --- |
| chrome | 27/27 | 27/27 | 25/25 | 27/27 | 27/27 |
| firefox | 27/27 | 27/27 | 25/25 | 27/27 | 27/27 |

CPU comparisons excluded: timers-fixed-settle, fetch-json-dom. Stable CPU observations are incomplete for these tasks; latency/RSS/throughput remain eligible. CPU uses inclusive own+waited-child Darwin counters converted from Mach ticks, separately validated against wait4; finite collection windows are not atomic or hard quotas.

### Independent run 1

Each cell is Rook / Chrome / Firefox. Setup excluded; all unfavorable/outlier samples remain in raw evidence.

| Task | p50 ms | p95 ms | Tree CPU ms | Tree RSS MiB | Serial workflows/s |
| --- | --- | --- | --- | --- | --- |
| static-extract | 3.119 / 9.120 / 7.453 | 3.714 / 13.865 / 10.607 | 2.370 / 17.453 / 17.052 | 23.281 / 1217.969 / 1773.328 | 467.013 / 145.568 / 153.304 |
| inline-dom | 2.902 / 8.164 / 7.106 | 3.343 / 13.160 / 10.027 | 2.313 / 17.238 / 15.220 | 23.109 / 1205.281 / 1758.766 | 414.726 / 147.103 / 159.282 |
| create-query-150-nodes | 4.672 / 8.296 / 7.608 | 5.107 / 15.344 / 10.693 | 4.527 / 20.503 / 16.555 | 28.594 / 1229.562 / 1812.500 | 241.348 / 121.136 / 143.265 |
| fill-click-events | 3.174 / 7.026 / 7.060 | 3.639 / 8.992 / 9.273 | 2.717 / 17.390 / 16.454 | 24.016 / 1182.984 / 1778.422 | 382.527 / 139.825 / 164.054 |
| external-blocking-defer | 4.531 / 9.126 / 10.320 | 5.483 / 14.980 / 12.848 | 3.298 / 20.870 / 20.832 | 24.266 / 1195.750 / 1772.250 | 266.673 / 143.324 / 99.072 |
| timers-fixed-settle | 1015.918 / 1024.728 / 1028.872 | 1018.641 / 1031.737 / 1033.271 | Excluded | 23.375 / 874.266 / 1791.125 | 0.985 / 0.973 / 0.974 |
| async-document-load | 3.496 / 6.188 / 8.426 | 4.149 / 10.407 / 11.814 | 2.687 / 16.789 / 16.876 | 23.656 / 1222.750 / 1774.438 | 342.833 / 126.207 / 117.362 |
| dynamic-inline-ordered | 4.162 / 8.427 / 9.555 | 4.912 / 12.366 / 12.636 | 3.409 / 18.575 / 20.117 | 24.297 / 1238.312 / 1765.016 | 315.011 / 130.803 / 112.108 |
| fetch-json-dom | 1015.978 / 1026.905 / 1028.591 | 1019.838 / 1032.252 / 1034.558 | Excluded | 25.578 / 875.078 / 1794.234 | 0.984 / 0.972 / 0.974 |
| fragment-insertion | 3.556 / 7.469 / 7.789 | 3.871 / 11.878 / 10.442 | 2.926 / 18.090 / 19.919 | 24.266 / 1239.656 / 1767.672 | 377.240 / 149.515 / 149.654 |
| template-fragment-move | 2.850 / 6.090 / 6.886 | 3.440 / 8.173 / 9.116 | 2.384 / 14.997 / 16.059 | 23.984 / 1254.078 / 1774.078 | 412.084 / 147.904 / 174.512 |
| variadic-dom-mutations | 3.257 / 6.868 / 6.998 | 3.753 / 10.303 / 8.174 | 2.695 / 16.793 / 14.932 | 24.188 / 1175.516 / 1760.453 | 373.385 / 137.533 / 106.480 |
| svg-mathml-namespaces | 3.381 / 8.228 / 7.720 | 3.790 / 10.681 / 13.331 | 2.772 / 17.745 / 18.447 | 23.984 / 1187.156 / 1790.266 | 421.617 / 158.902 / 168.540 |
| html-character-references | 3.030 / 6.776 / 7.141 | 3.371 / 11.782 / 12.965 | 2.327 / 16.611 / 15.929 | 23.266 / 1261.719 / 1784.125 | 373.112 / 120.526 / 155.450 |
| module-graph-live-bindings | 5.394 / 11.029 / 12.946 | 6.073 / 15.292 / 47.948 | 3.810 / 22.903 / 24.241 | 24.422 / 1174.969 / 1908.094 | 237.050 / 119.415 / 102.275 |
| import-map-json-dom | 4.767 / 8.673 / 10.518 | 5.269 / 13.569 / 14.221 | 3.564 / 20.427 / 19.385 | 24.078 / 1229.891 / 1757.625 | 261.044 / 116.667 / 88.686 |
| css-cascade-dom | 3.374 / 7.105 / 7.317 | 3.846 / 12.116 / 10.489 | 2.861 / 16.733 / 17.295 | 25.000 / 1189.219 / 1782.688 | 369.469 / 166.185 / 102.755 |
| external-css-import-dom | 4.698 / 8.515 / 11.759 | 5.246 / 14.274 / 50.616 | 3.511 / 19.401 / 23.546 | 24.688 / 1172.469 / 1912.172 | 263.405 / 115.970 / 85.335 |
| font-shorthand-dom | 3.541 / 7.273 / 7.076 | 3.983 / 11.304 / 10.654 | 3.047 / 16.943 / 20.846 | 25.016 / 1249.531 / 1788.234 | 330.811 / 141.113 / 172.201 |
| normal-flow-geometry | 3.797 / 7.446 / 7.463 | 4.283 / 11.360 / 10.561 | 3.222 / 16.309 / 17.493 | 25.547 / 1189.266 / 1768.500 | 315.484 / 150.290 / 72.775 |
| atomic-inline-geometry | 3.714 / 6.864 / 6.618 | 4.275 / 9.388 / 10.652 | 3.262 / 14.638 / 14.571 | 25.875 / 1169.594 / 1788.469 | 312.706 / 136.688 / 126.961 |
| flex-geometry | 3.961 / 7.327 / 7.405 | 4.540 / 14.247 / 12.043 | 3.433 / 15.630 / 18.993 | 25.781 / 1203.156 / 1762.797 | 319.995 / 162.223 / 124.292 |
| image-intrinsic-geometry | 3.958 / 7.010 / 9.138 | 4.391 / 10.764 / 11.723 | 3.252 / 17.867 / 18.950 | 26.266 / 1227.812 / 1772.203 | 302.485 / 143.758 / 118.899 |
| history-route-dom | 3.729 / 10.877 / 10.460 | 4.253 / 15.801 / 36.253 | 3.169 / 22.705 / 23.630 | 24.297 / 1183.141 / 1724.812 | 334.871 / 114.995 / 102.297 |
| url-route-dom | 3.447 / 8.856 / 8.861 | 3.995 / 11.589 / 12.121 | 2.981 / 21.140 / 20.054 | 24.609 / 1227.688 / 1601.469 | 329.818 / 96.539 / 95.112 |
| dataset-live-native-view | 3.130 / 7.771 / 8.838 | 3.534 / 12.957 / 44.039 | 2.592 / 17.072 / 23.882 | 23.344 / 1180.922 / 1902.531 | 447.116 / 156.580 / 163.312 |
| clone-live-native-state | 3.438 / 7.853 / 7.460 | 3.949 / 12.722 / 9.468 | 2.874 / 18.561 / 15.512 | 24.188 / 1173.406 / 1786.016 | 345.572 / 136.479 / 115.882 |

### Independent run 2

Each cell is Rook / Chrome / Firefox. Setup excluded; all unfavorable/outlier samples remain in raw evidence.

| Task | p50 ms | p95 ms | Tree CPU ms | Tree RSS MiB | Serial workflows/s |
| --- | --- | --- | --- | --- | --- |
| static-extract | 3.005 / 7.649 / 7.277 | 3.461 / 14.458 / 9.986 | 2.366 / 17.062 / 15.459 | 23.391 / 1218.156 / 1774.031 | 385.147 / 130.801 / 160.493 |
| inline-dom | 3.009 / 7.346 / 7.392 | 3.553 / 12.932 / 9.925 | 2.387 / 16.692 / 19.559 | 22.750 / 1199.031 / 1772.641 | 422.462 / 166.779 / 187.118 |
| create-query-150-nodes | 4.558 / 7.440 / 7.030 | 5.137 / 12.337 / 9.753 | 4.330 / 18.549 / 16.096 | 28.516 / 1227.078 / 1812.328 | 238.354 / 115.317 / 133.974 |
| fill-click-events | 3.504 / 7.812 / 7.103 | 4.061 / 11.277 / 11.446 | 2.986 / 18.521 / 17.763 | 23.953 / 1240.812 / 1763.312 | 400.486 / 156.132 / 172.869 |
| external-blocking-defer | 4.347 / 7.324 / 9.734 | 5.265 / 11.575 / 14.813 | 3.219 / 19.875 / 18.123 | 24.484 / 1169.141 / 1760.109 | 256.758 / 117.764 / 80.719 |
| timers-fixed-settle | 1016.147 / 1026.068 / 1029.614 | 1019.052 / 1032.941 / 1033.815 | Excluded | 23.797 / 874.984 / 1787.844 | 0.984 / 0.972 / 0.974 |
| async-document-load | 3.605 / 7.163 / 8.780 | 4.034 / 11.387 / 12.546 | 2.844 / 16.954 / 18.684 | 23.656 / 1217.359 / 1777.391 | 350.726 / 138.441 / 135.598 |
| dynamic-inline-ordered | 4.306 / 10.387 / 9.678 | 4.855 / 16.009 / 12.752 | 3.477 / 19.334 / 19.340 | 24.234 / 1227.750 / 1775.219 | 308.735 / 120.373 / 112.665 |
| fetch-json-dom | 1015.736 / 1026.110 / 1027.776 | 1018.959 / 1035.784 / 1035.665 | Excluded | 25.500 / 874.250 / 1787.016 | 0.983 / 0.971 / 0.974 |
| fragment-insertion | 3.351 / 7.252 / 7.210 | 3.863 / 13.098 / 9.769 | 2.845 / 16.828 / 17.856 | 24.250 / 1178.328 / 1778.453 | 341.296 / 136.431 / 151.037 |
| template-fragment-move | 3.190 / 6.992 / 6.798 | 3.614 / 10.248 / 10.170 | 2.658 / 16.596 / 16.724 | 23.984 / 1214.516 / 1760.031 | 408.472 / 164.370 / 127.648 |
| variadic-dom-mutations | 3.164 / 6.610 / 6.618 | 3.595 / 12.222 / 8.375 | 2.665 / 16.064 / 14.275 | 24.172 / 1174.469 / 1802.953 | 359.948 / 135.798 / 136.025 |
| svg-mathml-namespaces | 3.303 / 8.340 / 7.383 | 3.759 / 13.472 / 9.771 | 2.696 / 17.456 / 17.817 | 24.047 / 1225.703 / 1787.562 | 431.472 / 140.304 / 171.479 |
| html-character-references | 3.059 / 7.673 / 6.918 | 3.444 / 11.781 / 11.944 | 2.392 / 16.864 / 15.417 | 23.312 / 1196.656 / 1784.203 | 396.706 / 126.575 / 126.454 |
| module-graph-live-bindings | 5.452 / 12.418 / 12.548 | 6.412 / 15.386 / 47.981 | 3.930 / 22.617 / 24.579 | 24.031 / 1176.062 / 1904.609 | 241.520 / 112.603 / 91.688 |
| import-map-json-dom | 4.744 / 10.569 / 10.403 | 5.683 / 16.526 / 15.728 | 3.417 / 22.583 / 20.692 | 24.047 / 1183.906 / 1766.000 | 265.246 / 123.681 / 95.764 |
| css-cascade-dom | 3.364 / 6.535 / 6.905 | 3.914 / 9.568 / 8.945 | 2.824 / 15.535 / 19.272 | 24.938 / 1227.781 / 1782.828 | 354.998 / 151.669 / 178.917 |
| external-css-import-dom | 4.659 / 8.801 / 11.811 | 5.004 / 12.875 / 26.521 | 3.446 / 19.410 / 22.323 | 24.688 / 1176.250 / 1859.844 | 276.242 / 127.472 / 89.381 |
| font-shorthand-dom | 3.411 / 6.639 / 6.837 | 4.074 / 10.590 / 8.641 | 2.909 / 16.736 / 17.265 | 24.922 / 1203.031 / 1773.125 | 372.558 / 163.094 / 175.115 |
| normal-flow-geometry | 3.799 / 7.841 / 7.333 | 4.534 / 13.996 / 11.744 | 3.265 / 15.299 / 16.897 | 25.375 / 1227.562 / 1770.125 | 329.750 / 150.123 / 159.917 |
| atomic-inline-geometry | 3.773 / 6.778 / 7.146 | 4.616 / 10.143 / 10.649 | 3.312 / 15.821 / 15.517 | 25.891 / 1168.297 / 1770.656 | 305.672 / 150.436 / 125.415 |
| flex-geometry | 3.884 / 6.662 / 7.254 | 4.691 / 12.435 / 11.451 | 3.390 / 15.383 / 19.289 | 25.891 / 1246.828 / 1759.438 | 291.919 / 144.900 / 124.132 |
| image-intrinsic-geometry | 4.120 / 7.976 / 9.192 | 4.776 / 14.120 / 12.622 | 3.411 / 19.815 / 18.695 | 26.266 / 1246.719 / 1775.641 | 324.022 / 160.729 / 136.774 |
| history-route-dom | 3.518 / 8.878 / 9.672 | 4.163 / 15.969 / 11.929 | 3.028 / 23.330 / 21.074 | 24.281 / 1180.688 / 1666.984 | 312.215 / 98.695 / 74.156 |
| url-route-dom | 3.607 / 9.230 / 9.356 | 4.191 / 13.107 / 12.296 | 3.131 / 22.089 / 22.137 | 24.547 / 1213.734 / 1614.547 | 342.226 / 96.038 / 77.500 |
| dataset-live-native-view | 3.135 / 8.329 / 7.631 | 3.558 / 12.592 / 9.864 | 2.541 / 16.192 / 16.997 | 23.672 / 1192.578 / 1769.984 | 378.246 / 144.886 / 156.002 |
| clone-live-native-state | 3.282 / 6.996 / 7.105 | 3.915 / 11.775 / 10.286 | 2.781 / 18.195 / 14.851 | 24.297 / 1178.172 / 1791.500 | 371.057 / 150.399 / 150.492 |

Raw independent SHA-256: `58efef885ff09f365343eb171f820bacee0cfd881713da3ccb975f63606141c2` and `739c84b2319ea125a8d7840f9bc0f18c1735872adcb19002e4b6d6d626bf8544`. Both raw runs are reconstructable from the retained consolidated report.
