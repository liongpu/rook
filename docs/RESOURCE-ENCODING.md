# External script and stylesheet byte decoding

Rook 0.48 extends the buffered document encoding work to classic scripts,
ES/JSON modules and external/imported CSS. It reuses encoding_rs0.8.44 with the
existing alloc-only pin and notices. No new dependency or unsafe bridge is added.
Selection, native preparation, resource policy and DOM integration remain Rook
Rust code. This is a bounded headless subset, not full browser conformance.

Native preparation selects a supported script/link charset label or the
document encoding. The resulting canonical name is bounded to63 ASCII bytes in
typed IPC; UTF-8 defaults are omitted. Module/image requests cannot carry this
legacy fallback. The broker rejects invalid canonical labels before transport.
HTMLScriptElement and HTMLLinkElement expose branded charset reflection, but
page getters, constructors and getAttribute overrides do not select native IO
metadata. Changing a started script's charset does not reprepare its request.

Classic scripts choose BOM, supported HTTP charset, then the prepared fallback.
Modules and JSON modules always decode UTF-8 with replacement, ignore element,
document and HTTP legacy charset hints, and remove only an initial UTF-8 BOM.
UTF-16 BOMs do not select module encodings. Malformed delimiters follow the codec
replacement rules; the VM/JSON parser handles resulting source syntax normally.
The existing conservative JS/JSON MIME checks remain stricter than all classic
script web-compatibility behavior. See the
[HTML script preparation](https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element)
and [script fetching rules](https://html.spec.whatwg.org/multipage/webappapis.html#fetching-scripts).

CSS chooses BOM, supported HTTP charset, an exact initial @charset declaration
within1024 bytes, then the supplied environment or UTF-8. That declaration must
use the literal lowercase ASCII prefix, one space, double quotes and immediate
semicolon. A UTF-16 declaration selects UTF-8; HTTP/environment UTF-16 remain
valid fallbacks. Inline styles remain character input and ignore a charset
attribute. Their imports inherit document encoding. External imports inherit
their parent stylesheet's effective encoding, including after redirects, through
a broker-owned reply field. CSS import URL query parsing remains UTF-8.
See [CSS Syntax byte decoding](https://drafts.csswg.org/css-syntax-3/#input-byte-stream)
and [independent imports/environment encoding](https://drafts.csswg.org/css-cascade-5/#import-processing).

Per-root graph identity includes URL and fallback encoding. A response stores
its effective encoding separately, and redirect aliases retain request fallback
identity. A changed link charset prepares a new version; a late retired response
cannot apply rules, notify load again or discover imports. Existing CSS graph,
source/order and version bounds still apply. Full CSSOM, cache/cycle/scheduling
and HTTP-cache conformance remain open.

Integrity verifies HTTP representation bytes after content decompression and
before character decoding. A digest of normalized Unicode does not authorize a
different byte response, including legacy and malformed source. Gzip cases
retain both wire and representation digests. CORS/CORP, mixed-content, DNS
pinning, redirects, SSRF, CSP and resource-kind grants remain on the existing
broker path. The existing UTF-8-only header rejection is removed; MIME, status,
origin and byte checks remain separate from successful character decoding.

Checkpoint0.49 raises encoded/decoded script caps to 2 MiB/file and total page
script source to 8 MiB. CSS retains independent 64 KiB encoded/decoded caps.
See [SCRIPT-STREAMING.md](SCRIPT-STREAMING.md). Chunked
codec output checks the cap before appending, including malformed/legacy
expansion; valid UTF-8/ASCII source reuses the incoming buffer. Existing total
source/token/deadline/IPC bounds remain. These are bounded accounting and
deadline rules, not hard native process CPU/RSS enforcement.

The strict owned HTTP corpus has141 complete graphs, covering40 codec families,
fallback/HTTP/BOM precedence, malformed delimiters, UTF-16 document/attribute
and inline import environments, modules/JSON, strict @charset variants,
redirects, SRI and gzip.140 outputs are shared with installed Chrome159. One
controlled overlapping child URL uses different parent encodings: Chrome
coalesces the pending URL with its first decoding, while Rook decodes each
environment independently. Serialized completion and distinct-URL controls
are shared. This reference difference is explicit and excluded from shared or
performance wins. Server request barriers make the overlap scenario explicit;
it is not a timing benchmark.

On the same final corpus the retained0.47 pair passes7/141 native contracts,
while0.48 passes141/141. This is a functionality differential, not a speed claim.
Thirty-four actual MCP probes cover private preparation, interface brands,
session separation, integrity, byte caps/MIME, pending version replacement,
inert script/CSP/SSRF and recovery. The AI example opens a page, requires a
legacy script and imported CSS, fills a field and clicks to perform an actual
HTTP POST. Five thousand deterministic malformed resource byte samples are
smoke tests, not sustained fuzz, sanitizer coverage or an independent audit.

Run scripts/check_resource_encoding.py, scripts/check_resource_encoding_isolation.py
and examples/resource_encoding.py with the executable as first argument, or the
complete frozen CHECKPOINTS.md workflow. Strict mode is the formal default;
discovery-only mismatches against the previous pair never qualify as passing
gates or performance evidence. Current outputs are resource-encoding-correctness.json
and resource-encoding-isolation.json in reports/latest. See VALIDATION.md and
WARM-BENCHMARKS.vi.md for the sealed pair, actual eligible metrics and limitations.
Full origins/frames/desktop, HTML/CSS/WebIDL, hard resource isolation, sustained
fuzz/audit and release/update gates remain open. The full goal remains active.
