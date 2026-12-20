# Third-party components

Rook embeds V8 via Rusty V8. Their licenses are included at:

- `licenses/V8-BSD.txt` — V8 commit 297f7771e10071f09a77a53b3d1955957e4ceca5.
- `licenses/rusty-v8-MIT.txt` — Rusty V8 v158.1.0.

Cargo.lock records the Rust dependencies. The macOS preview can include a
dependency inventory and checksum-verified license files for the selected
release pair. It also carries V8, ICU, LLVM and Rust standard-library notices
for review. Native link attribution and review of license obligations remain
release gates. [Inventory generation and bundle verification](docs/MACOS-PREVIEW.md#danh-mục-dependency-và-notice)

Pinned upstream artifact metadata and digest: `build/v8-artifacts.json`.
The verified build script does not disable TLS verification. Exact version/hash
pinning must be paired with an active dependency security update process.

WHATWG HTML character reference data (2,231 entries) is incorporated as a sorted
Rust table, with source size/SHA-256 pinned in `build/html-entities.json`.
The original data and transformed table are retained; decoder/generator are
original Rook code. Attribution and BSD-3-Clause text are included at
`licenses/WHATWG-BSD-3-Clause.txt`, following WHATWG IPR policy 7.1.1.

Text-control caret/forward-delete and CSS word segmentation use the Cargo.lock-pinned
unicode-segmentation 1.13.3 package, MIT license selected; its notice is retained
at `licenses/unicode-segmentation-1.13.3-MIT.txt`.
Original Rook backward-delete logic also uses transformed Unicode 17 Emoji and
general-category Mark data. Source files and generated lookup table are retained,
with size/SHA-256 pins in `build/unicode-editing.json`. Unicode License V3 is at
`licenses/UNICODE-LICENSE-V3.txt`; the build checks its pin along with the data.
These additions do not complete the release notice/audit gates listed above.

Native CSS case mapping uses ICU4X 2.4.0 compiled casing data, locale parsing
and the writeable interface. The pinned versions and crate checksums are in
`build/layout-dependencies.json`. The package license is retained at
`licenses/layout/icu4x-UNICODE-LICENSE.txt`.

## Public Suffix List (PSL)

The unmodified ICANN and PRIVATE suffix data is Mozilla Public License 2.0 data
from https://github.com/publicsuffix/list at revision
`52389f110536e0a394bb64e93ed532183506f2da`. Original source comments and notice
are retained in `crates/rook-net/data/public_suffix_list.dat`; the full license
is `licenses/publicsuffix-MPL-2.0.txt`. `build/public-suffix.json` pins source URLs,
byte sizes and SHA-256. `scripts/verify_psl.py` is an offline build gate.
`crates/rook-net/build.rs` derives canonical ASCII normal/wildcard/exception tables
through the existing URL IDNA implementation and embeds them in the broker.
These derived data tables retain the PSL's MPL2 provenance; source is supplied
in this repository with the original file. The official `tests/test_psl.txt`
corpus from the same revision is retained as `crates/rook-net/data/test_psl.txt`
under its original CC0 dedication. Rook's parser/matcher/jar/date code is original.

## Web Platform Tests HTML tree data

The unmodified `tables01.dat`, `adoption01.dat`, `adoption02.dat` and
`scripted_adoption01.dat` corpora (all42 cases) and tree-test format README
come from web-platform-tests/wpt revision
`34606f66d07b707f636765459aa6a9cf2ec165c1`, directory
`html/syntax/parsing/resources`. Files remain in `crates/rook-dom/data`, with
upstream copyright/3-Clause BSD terms in `licenses/WPT-LICENSE.txt` and source
URLs, exact byte sizes, SHA-256 and Git blob SHA-1 in `build/html-tree-tests.json`.
The offline verification gate is `scripts/verify_html_tree_tests.py`. No upstream
parser or runner code is executed or incorporated; Rook's parser and runners are
original. Passing this corpus does not establish full WPT/HTML conformance.

Five unmodified form-owner test files from that same WPT revision are retained
in crates/rook-dom/data/wpt-forms with pins in build/form-owner-tests.json under
the same upstream BSD terms. The original local runner executes the complete
source files over owned HTTP using a reduced synchronous assertion shim instead
of the upstream testharness/report scripts. This is not full WPT harness or
browser conformance proof.

Three complete form indexed/named WPT sources from that same revision are retained
in crates/rook-dom/data/wpt-form-names, pinned in build/form-names-tests.json under
the same BSD notice. The original reduced synchronous assert/test/cleanup runner
executes them over owned HTTP; upstream harness code is not incorporated. Actual
installed-Chrome failures and native standard results remain distinct.

The entire unmodified WPT `html/syntax/parsing/resources/doctype01.dat` corpus
is pinned in `build/doctype-tests.json` at the same WPT revision. The retained
[WPT BSD notice](licenses/WPT-LICENSE.txt) applies. Original tokenizer, document
mode selection, DOM bindings and owned runners were written for Rook.

The complete unmodified WPT comments01.dat tree corpus shares the same WPT pin
and [BSD notice](licenses/WPT-LICENSE.txt); its bytes/Git blob are recorded in
`build/tokenizer-tests.json`. Rook's tag/comment/raw-state scans and owned runners
are original implementations.

The complete unmodified WPT tests1.dat (112 cases) and
processing-instructions.dat (124 cases) use that same revision and BSD notice.
Their exact source bytes and Git blobs are pinned in build/document-tests.json;
script-on/off metadata is preserved. The long attribute-name case remains in
the source and is reported as an explicit resource rejection, not a standard
tree pass. Original Rook document/PI parsers and runners incorporate no upstream
parser implementation.

Twelve complete body/context corpora (inbody01, blocks, ruby, noscript01 and
tests2 through tests9) from that same WPT revision are retained unmodified in
crates/rook-dom/data, with bytes/SHA256/Git-blob pins in build/body-tests.json
and the same WPT BSD notice. Original Rook test readers preserve descriptions,
fragment contexts and requested scripting modes; upstream parser/runner code is
not incorporated or executed. These327 cases do not establish full conformance.

## Document and scalar form codecs

Rook uses encoding_rs0.8.44 with alloc only and default features disabled for
network document/classic/module/CSS decoding and scalar form/HTML URL encoding. The original Rust
selection, bounds, DOM metadata and broker integration are Rook code; codec
tables and algorithms are upstream. encoding_rs requires (Apache-2.0 OR MIT)
AND BSD-3-Clause; all LICENSE-APACHE, LICENSE-MIT, LICENSE-WHATWG and COPYRIGHT
notices are retained in licenses/encoding.

Exact selected dependency records/checksums and notices for encoding_rs, cfg-if,
multiversion_no_op, scopeguard, simdutf8, build-time rustversion and the x86-only
core_detect lock entry are in build/encoding-dependencies.json. core_detect is
not built on this aarch64 checkpoint. scripts/verify_encoding.py verifies the
pinned declarations, lock records, notices and independent data offline, also
under Python -O. This selected closure is not a complete product SBOM or audit.

The complete unmodified WHATWG encodings.json comes from revision
45c90d7e46727d282aaf7794fbae60973831749b, retained in
crates/rook-net/data/encodings.json with its exact bytes/SHA256 in the same
manifest.40 encodings/228 labels are reference test data; Rook does not compile
a generated codec from this JSON. The upstream CC-BY4.0/source-code BSD notice
is retained as licenses/encoding/WHATWG-encoding-LICENSE.txt. Owned HTTP byte,
form and authority corpora/runners are original, not unmodified WPT sources.
# Lodash test fixture

The unmodified Lodash4.18.1 bundle in `benchmarks/vendor/lodash-4.18.1.js` is an
owned correctness fixture, not a shipped runtime dependency. Source and notice
are pinned in `build/script-fixtures.json`; original upstream commit is
`cb0b9b9212521c08e3eafe7c8cb0af1b42b6649e`. Copyright OpenJS Foundation and other
contributors; based on Underscore.js, copyright Jeremy Ashkenas, DocumentCloud
and Investigative Reporters & Editors. The full MIT notices are retained in
`licenses/lodash-4.18.1-LICENSE.txt` and the bundle's original header. Verify
offline with `python3 scripts/verify_script_fixtures.py --check`.

## Reqwest preconfigured TLS patch

Reqwest 0.13.5 source is retained at `vendor/reqwest-0.13.5` under the original
MIT/Apache-2.0 terms; both original license files remain in that directory.
Archive/source revision and every original/current file digest are recorded in
`build/reqwest-source.json`. Three modified files add an explicit-config-only
Rustls feature, fail-closed generic fallback and scoped unused-helper linting;
original copies are retained at `vendor/upstream-reqwest-0.13.5`. The HTTP and
preconfigured TLS connector implementation is unchanged. See
[transport TLS](docs/TRANSPORT-TLS.md) for exact patch, verification and update
obligations. This is a maintained local fork, not an unmodified upstream crate
or a completed release notice/security review.

## Benchmark-only WebSocket client

Firefox reference/measurement helpers use the exact universal pure-Python
websockets 17.4 wheel pinned by URL/size/SHA-256 in
`build/benchmark-websocket.json`. Its original license is retained at
`licenses/websockets-17.4-LICENSE.txt`. Installed Python source is verified
against its wheel RECORD and fingerprinted for reference runs. It is a benchmark
dependency, not a Rook runtime/native component. Installed Chrome/Firefox apps
are local reference programs; their binaries are not redistributed by this repo.
See [reference browsers](docs/REFERENCE-BROWSERS.md) for scope and limits.

## Preview update tools

The separately installed macOS preview updater and publisher use python-tuf,
Securesystemslib, urllib3, cryptography, cffi, pycparser and Certifi. The pinned
wheel URLs and hashes are in `build/preview-update-requirements.txt`. The wheel
distributions carry their upstream notices. The browser ZIP and Rust runtime
remain independent of these Python tools. See [preview updates](docs/PREVIEW-UPDATES.md).

## URL parser and original API corrections

The exact url2.5.9 registry source is retained in `vendor/url-2.5.9` under
its original MIT/Apache-2.0 licenses. Archive digest and every original/current
file digest are recorded in `build/url-source.json`. Four modified source files
correct path/relative/file/API handling and non-strict ASCII domain parsing;
original copies are in `vendor/upstream-url-2.5.9`. This is a maintained local
fork shared by broker and public URL APIs, not an unmodified upstream crate.
It adds no registry package, unsafe bridge or IO permission.

Complete unmodified WPT URL parser, JavaScript-only and setter data are retained
in `benchmarks/vendor/wpt-urltestdata.json`,
`benchmarks/vendor/wpt-urltestdata-javascript-only.json` and
`benchmarks/vendor/wpt-setters_tests.json`. WPT source commit, Git blob identity,
bytes and SHA-256 are pinned in `build/url-tests.json`; the original WPT license
is in `licenses/WPT-LICENSE.txt`. Drivers and additional API/authority tests are
original and do not constitute the full WPT harness or conformance suite. Verify
both source closures offline with `python3 scripts/verify_url.py --check`.

The original rook-process reader links the macOS-provided libproc/System APIs
through a small read-only FFI scope. No new registry dependency or OS binary/source
is redistributed. SDK structure offsets are independently compiled and checked;
resource sampling is not a kernel hard memory limit or an independent audit.

The original rook-channel uses macOS-provided kqueue/kevent64 and owned-descriptor
flags in one scoped module. Public-SDK structure/constant probes and source pins
are in build/wake-channel.json and scripts/check_wake_channel.py. It adds no
registry dependency or redistributed OS implementation. Precise wakeups can cost
energy; source pins are not an independent security or release/energy audit.
