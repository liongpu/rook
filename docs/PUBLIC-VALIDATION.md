# Initial public validation

Rook is an experimental engine. The figures below come from a strict development build on Apple Silicon macOS. They cover the listed fixtures and public pages.

| Check | Result |
| --- | --- |
| Pinned Test262 module corpus | 594 selected tests and seven harness controls passed. For negative tests, the browser harness compares the rejection constructor with the expected type. |
| Pinned Test262 classic async scripts | 796 selected tests and eight controls passed. The Stage 3 await-dictionary proposal runs separately. |
| Owned module workflows | Rook and Chrome each passed 47 cases. The fixture for an unknown static import attribute checks the exception type and Rook's descendant request count. |
| Input and agent API | 66 interaction checks and 65 native MCP checks passed. |
| Real HTTPS | Python pathlib loaded with JavaScript enabled and passed the MutationObserver workflow. A separate public module fixture loaded JavaScript and JSON with integrity checks. |
| Strict/preview replay under host load | 271 of 272 runs passed with a 250 ms JavaScript execution limit. One strict run hit the deadline. The replay alternated strict execution and an unpacked, ad-hoc-signed ZIP made from the same browser build. |

The public documentation corpus returned three correct actions out of four. The GNU document could not be reached from the test host. Current production gates include stronger physical memory containment, independent security review, and an upgrade between two Developer ID-signed, notarized releases. The Entra reference flow has fixture coverage. Live staging sign-in depends on an application registration and a test tenant.

## Reproducing the checks

Use a strict build and the Python dependencies required by the relevant harness. The module comparison needs locally installed Chrome and Firefox versions matching the checked-in reference manifest. The Test262 input is pinned to [revision 2d7b22ad](https://github.com/tc39/test262/tree/2d7b22ad527737bf5017469aacffb5fa7ba19c60). Both Test262 drivers validate the archive digest and emit per-test results.

~~~sh
python3 scripts/check_runtime.py target/release/rook --require-heap-sandbox
python3 scripts/check_live_pathlib.py target/release/rook --output pathlib-check.json
python3 scripts/check_test262_modules.py target/release/rook --archive test262.tar.gz --output modules-check.json
~~~

The [URL and browser reference method](REFERENCE-BROWSERS.md) and [warm workloads](WARM-BENCHMARKS.vi.md) document how engine outputs and performance are measured. Report latency comparisons on workloads with matching expected outputs, and keep timeouts in the reliability totals.
