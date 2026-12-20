# Buffered document and scalar form encoding

Rook 0.47 adds byte decoding for network documents and carries the selected
encoding through its original Rust DOM, HTML URL and scalar form paths. V8
continues to receive Unicode; there is no Chromium/Blink/WebView dependency.
Codec algorithms/tables come from pinned encoding_rs 0.8.44 with alloc only.
Rook owns charset selection, bounded buffering, metadata and transport plumbing.
This does not complete the browser goal or establish production security.

The broker chooses a BOM before a supported HTTP charset, then a bounded
1024-byte metadata preflight and decoded head metadata, with Windows-1252 as
the fixed en-US network HTML fallback. HTML meta UTF-16 and x-user-defined
labels map to UTF-8 and Windows-1252 respectively. The preflight reuses original
Rust token/tree states, handles early noscript independently of script execution,
and does not resolve character references in raw attributes. It is a tested
buffered subset, not the literal complete standard byte prescan algorithm.
XML declaration compatibility here applies to HTML byte detection only.

Selection/redecoding of buffered bytes finishes before the first V8 page script
or resource discovery. There is no refetch. Malformed byte sequences use codec
replacement, with a document warning. Encoded, decoded and escaped/normalized
HTML each retain the existing 256 KiB cap; chunked codec output checks capacity
before appending. Native parser/DOM/work and IPC bounds still apply. Valid UTF-8
or ASCII-compatible ASCII decoding reuses the received buffer. The broker and
worker may each hold bounded copies; this is not a hard native process memory
or CPU limit.

Document.characterSet, charset and inputEncoding are readonly native metadata.
Trusted character loads remain UTF-8; fragment insertion never changes the
live document encoding. A consumed byte BOM is not removed again as Unicode,
including a second leading BOM. The worker rejects metadata replacement during
an existing execution transition. Page getter overrides do not select codecs.

HTML attribute/base URL queries use the document output encoding, while URL
paths/fragments and Fetch/JavaScript URL construction keep their URL-standard
UTF-8 behavior. Existing explicit percent escapes survive. Scalar forms select
the first supported accept-charset token, otherwise the document output encoding;
UTF-16/replacement output maps to UTF-8. Selection happens before entry-list and
formdata callbacks. Hidden _charset_ uses that selection for submission;
new FormData(form) retains UTF-8. Callback edits to entries remain effective.

GET/application-x-www-form-urlencoded percent-encodes the selected bytes.
Plain/multipart POST transports actual legacy octets, with decimal numeric
references for unencodable scalars. An optional byte body is mutually exclusive
with the existing UTF-8 string body. Both share the 256 KiB form cap and 512 KiB
IPC frame cap, so large byte-vector envelopes can be rejected earlier. No new
method/header/file/credential authority is added. Redirect 301/302/303 clears
rewritten POST bytes; 307/308 preserves them. Broker origin, TLS, downgrade and
SSRF policies still apply.

The complete independent WHATWG encodings.json is pinned at commit
[45c90d7e46727d282aaf7794fbae60973831749b](https://github.com/whatwg/encoding/blob/45c90d7e46727d282aaf7794fbae60973831749b/encodings.json):
40 encodings, 228 labels. Native checks cover every label and malformed/expansion
boundaries. Seven codec dependency records include notices and the x86-only
core_detect lock entry, which is not built on this aarch64 checkpoint. See
[dependency pins](../build/encoding-dependencies.json) and
[offline verifier](../scripts/verify_encoding.py).

The owned HTTP byte corpus has 326 complete documents and 324 shared Chrome159
outputs, including all 228 labels, codec families, malformed delimiters, BOM,
header/meta/raw/template/namespace/noscript and plain/JSON cases. Two duplicate
charset reference cases retain the first attribute per the scoped HTML rules;
installed Chrome chooses the second. They are explicit differences, excluded
from shared claims. These are owned byte contracts, not unmodified WPT files.
Forty scalar form captures compare exact query/body/Origin bytes with Chrome,
normalizing only random multipart boundaries. Twenty-eight actual MCP probes
cover native identity, separate sessions, byte caps/recovery, stale references,
legacy AI POST, redirects and SSRF. Five thousand deterministic malformed byte
samples are smoke tests, not sustained fuzz, sanitizer coverage or an audit.

Run the complete frozen checkpoint gates as documented in CHECKPOINTS.md.
Individual commands are check_encoding.py, check_encoding_forms.py,
check_encoding_isolation.py and examples/encoding.py, with the Rook executable
as the first argument. Reports are encoding-correctness.json,
encoding-forms.json and encoding-isolation.json under reports/latest.

Streaming parsing/restarts, document.write, frame/history/locale inference,
full form/file/Blob/WebIDL and arbitrary-site compatibility remain open.
At0.47 external classic/module/CSS resources retained strict UTF-8 policy.
Checkpoint0.48 extends those paths; see RESOURCE-ENCODING.md. SRI continues
to hash representation bytes before character decoding. Security hard limits, sustained
fuzz/audit, desktop integration, release signing/update and Firefox/Chrome parity
remain separate full-goal gates. See VALIDATION.md for the measured pair and
eligible Obscura comparisons; this feature alone is no performance-win claim.

The existing native-form-post benchmark contract requires UTF-8 scalar output.
Its ASCII form fixture now explicitly sets accept-charset=UTF-8 for both engines;
previously the fixture left encoding unspecified while its server decoded UTF-8.
The first full regression attempt also updated the old rejection of an empty
UTF-16 BOM document. Both superseded runs and their causes are retained in the
sealed pre-measure diagnostics. Full frozen gates restart after these changes;
no failed performance samples or incompatible profile outputs are selected away.
