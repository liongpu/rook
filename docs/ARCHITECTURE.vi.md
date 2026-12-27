# Kiến trúc Rook 0.58

Explicit AI Wait dùng bounded input channel với owned macOS timer giảm coalescing;
FIFO/backpressure vẫn do Rust giữ. Một kernel queue với hai event ID cố định,
không thêm thread/IO grant/QoS. Chỉ Wait tối đa2s dùng đường chính xác; background
giữ blocking cũ. Xem [PRECISE-WAIT.md](PRECISE-WAIT.md) cho ABI, race/FD gates,
energy tradeoff và các giới hạn còn mở.

```text
trusted CLI / local AI NDJSON client
              |
rook broker (Rust, không link V8)
  - bounded framing, session/ref/generation/epoch checks
  - HTTP(S): URL/IP, bounded DNS pool, DNS pin, TLS roots, redirects/body bounds
  - worker deadline, bounded pipes, env_clear, kill/reap
  - parent resource guard: lifetime CPU / sampled RSS / observed task peak
              |
macOS sandbox-exec deny-default
              |
rook-worker -> rook-runtime -> V8 + Rust DOM
  - one isolate/DOM per document, fresh isolate on navigation
  - incremental bounded HTML parser, original arena DOM/selectors
  - classic inline/blocking/defer/async/dynamic, idle event loop, semantic snapshot
  - native target/revision checks before actions, V8 execution watchdog
```

Cold CLI tạo process/realm mới mỗi lần. Agent giữ một worker cho mỗi session và
một isolate cho document; navigation reset/drop realm cũ trước khi fetch. Không
share DOM, JS heap hoặc mutable page globals giữa session/document. API chỉ là
local stdio, không có network listener/auth gateway. Ref gắn randomized broker
run, session, document generation, DOM revision và snapshot epoch; broker chỉ
chấp nhận ref đã công bố trong response mới nhất. Worker kiểm lại revision và
target trong Rust trước controller callback, không sinh JS từ fill value.

Rust browser core cấm unsafe; rook-process có module riêng cho hai lời gọi
OS read-only, rook-channel có module riêng cho owned kqueue/kevent64 và FD flags.
Hai crate dùng deny ngoài scope đó. V8/bindings và dependencies có FFI/C++/JIT, cần
review/cập nhật riêng. Global V8 handles được drop trước isolate sở hữu chúng.
V8 heap sandbox chưa bật trong upstream artifact đang pin. OS sandbox là lớp
khác: chặn đọc nội dung file riêng, ghi file, network và process creation trong
worker. Native probes có kiểm tra quyền thực tế và parent timeout/IPC bounds.
Profile cho đọc worker, thư viện hệ thống, random/timezone data, metadata file
và riêng root directory cần cho loader. Không suy ra chống mọi escape.

Broker giữ network authority; worker chỉ gửi URL navigation pending. Agent
chuyển mọi destination qua broker trước khi tạo document mới. Public GET giới
hạn HTTP/HTTPS ports 80/443, no URL credentials, no private/special-use IPs,
reject DNS answer có bất kỳ IP bị cấm, pin tất cả địa chỉ được duyệt vào client,
kiểm tra peer, revalidate mỗi hop và chặn HTTPS downgrade. Local fixtures chỉ
có exact literal-loopback-origin capability. TLS dùng Mozilla roots, không có
insecure bypass. Request/redirect/decompression/encoding/MIME/body bounds có tests.
Document và classic/CSS fallback chọn riêng; ES/JSON modules dùng UTF-8.
SRI xác minh representation bytes trước character decoding; xem RESOURCE-ENCODING.md.
DNS dùng pool hai thread/queue bốn job, tạo lười cho hostname và dùng chung qua
Broker clones; URL literal IP không khởi tạo pool. Không spawn vô hạn theo timeout.

HTML là subset có warnings rõ ràng; không HTML5 insertion modes đầy đủ. Classic
inline scripts chạy khi parser đi tới node tương ứng, không thấy future nodes.
Classic blocking scripts pause/resume parsing; defer runs after parse. Async and
dynamic scripts have a bounded private event/delivery path through a shared lazy
broker pool. Inline insertion executes synchronously; async=false executes in
order. Timer/script IO keeps running while the AI client is idle. Import maps/JSON
modules are implemented. Full scheduling/module policy and full Fetch/XHR remain
pending. Bounded Request/body/headers/preflight Fetch is implemented. CSP headers
can grant a classic inline parser script by SHA-256. Meta CSP revokes those grants.
Inline handlers, dynamic script sources, string code generation and Wasm compilation stay blocked under CSP.
Console/errors/
script result/snapshot đều có bounds. Private controller function giữ trong V8
handle ở Rust, không công bố page-callable privileged function. Event wrappers
chưa phải WebIDL conformance hoặc isolated agent world hoàn chỉnh.

## Còn thiếu trước production

Hard RSS/native/ArrayBuffer/CPU quotas, V8 heap sandbox source build, sandbox phát
hành đa nền tảng, origin/iframe/agent-cluster model, durable cookie profiles/shared-context storage/cache keys,
full SOP/CORS, autonomous navigation và full subresource scheduling. Network broker hiện ở process tin cậy;
network/decoders/storage cần utility-process boundaries phù hợp khi mở rộng.
`sandbox-exec` là facility macOS cũ, chưa phải release backend đã audit.

CSS/layout/render/hit testing, fonts/images/media/accessibility/UI, async Web APIs,
full HTML5/selectors/WebIDL và standards corpus là các workstream chưa hoàn thành.
Không coi text snapshot là pixel fidelity hay DOM click là trusted physical input.

Chỉ tối ưu sau khi có output đúng và số đo lặp lại. Không bỏ sandbox/TLS/policy để
so tốc độ. V8 heap used không phải process RSS; RSS có double counting shared pages
và sampling có thể hụt peak. Xem BENCHMARKS.vi.md và GOAL.vi.md.

## Resource handshake và event loop

Worker yêu cầu resource với generation/token, URL/CORS/SRI metadata. Broker lấy
origin từ document scope do mình sở hữu, không từ message của worker. Pool tải
async dùng chung hai thread/queue 64, tạo khi cần. Navigation hủy credit cũ và bỏ
late replies ở cả broker và worker. Mỗi command/reply có ID; resource events và
replies khác loại. Duplicate/invalid credit, replay IDs và stdio overflow bị
kill/reap ngay, có native probes. Typed frame bounds là 512 KiB.

Worker có input reader bounded, JS main loop và một output writer FIFO. Request
mạng được gửi ngay khi prepare; native loop nhận delivery mà không đợi AI gửi
lệnh. Rust timers dùng monotonic clock; loop chờ input/deadline, không polling
5-10 ms ở broker. Native wait tối đa hai giây, watchdog chỉ tính active JS/load
work. Mỗi worker tái dùng một luồng watchdog. Arm/disarm dùng cùng mutex với expiry
để deadline cũ không ngắt operation mới. Kết thúc tác vụ thu hồi handle isolate.
Worker thu hồi luồng watchdog khi đóng runtime.
Console/lỗi idle được buffer có bounds, không thêm public reply ngoài call.

Pending navigation không bị xóa. API call sau sẽ đi lại qua broker và bỏ thao tác
trên document cũ, trả interrupted_by_navigation. Automatic idle navigation và full
history/frame model còn thiếu. V8 platform foreground tasks cũng chưa được pump.
Giới hạn chi tiết, semantics và những phần còn thiếu ở RESOURCE-LOADING.md.

Broker nhận document HTTP/HTTPS với trần 1 MiB sau giải nén, giải mã charset
và chuẩn hóa thành HTML. Tài liệu lớn dùng header riêng và khối UTF-8 tối đa
32 KiB qua hàng đợi IPC với frame 512 KiB. Worker dựng realm và cấp storage
cho document sau khi nhận đủ các khối đúng request ID, generation và offset.
Broker tải và giải mã xong toàn bộ tài liệu trước giai đoạn này. HTML do client
truyền vào `load` và HTML fragment dùng trần 256 KiB riêng.

## Fetch API 0.16

Fetch promise delivery has a separate private controller and typed IPC frames.
The page cannot supply the document origin. Script and Fetch jobs share two
network threads and a bounded queue; fetch tokens and cancellation credits are
tracked separately per generation. Abort skips queued work and discards late
results; an already-running blocking socket call may finish within its deadline.
Opaque/opaqueredirect body, status, URL and headers are filtered in the broker
before IPC. CORS exposes only safelisted/explicit headers; Set-Cookie is excluded.
Request/body/custom headers/POST and native CORS preflight now use that same checked
transport. A per-document permission cache and atomic attempted-upload budget
survive concurrent jobs but reset across navigation/session scopes. Native header
guards and body/metadata bounds recheck the private Request serialization. No
streams, durable cookie profiles or full partitioned cache yet.
See FETCH.md for exact scope and remaining security/conformance work.

## HTML fragment staging 0.7

Rust stages fragments in a detached arena, validates combined depth/node/string
budgets and imports nodes atomically. Template contents use separate fragment
nodes; ancestor checks include host links while connectivity and selectors use
only real DOM parents. Parsed script inert flags are native and persistent.
Serialization is iterative/bounded and preserves attribute order. See
[FRAGMENTS.md](FRAGMENTS.md) for exact scope and remaining HTML5/owner-document gaps.

Navigator identity/capability subset và shared HTTP UA ở [NAVIGATOR.md](NAVIGATOR.md).

## Native batch mutations 0.9

ParentNode/ChildNode và replaceChild dùng Rust validation + viable sibling anchors.
JS chỉ kiểm brand/convert arguments trước native borrow; topology journal khôi phục
quota faults, không undo hierarchy-error conversion effects theo chuẩn. Script
post-connection bắt đầu sau khi cả batch được gắn và CSP được kiểm. Xem
[MUTATIONS.md](MUTATIONS.md) và raw corpus có bốn Chrome reference differences.

## Native namespaces 0.10

Element giữ namespace/prefix/local name; ordered attribute entries tách namespace
identity khỏi qualified name. HTML IDL/policy/action đọc native identity và null-
namespace attributes. Hai tree builders dùng chung foreign-content context,
SVG/MathML integration points và case adjustment. Snapshot có namespace URI và
đếm metadata vào output bound. Xem [NAMESPACES.md](NAMESPACES.md) về 48 output
cases, hai khác biệt Chrome và 22 authority checks. Không có foreign scripts,
XML document parsing hoặc full graphics/render; static inline SVG có subset ở0.30.

## Character references và V8 pool 0.11

Decoder Rust dùng bảng sorted static được generate từ WHATWG JSON có pin/hash.
Prefix search tối đa 32 bytes/name; numeric scanner saturating, giữ attribute
ambiguity và các context riêng. Runtime không parse table JSON. V8 protected
default platform đặt hai background job workers, không đổi sandbox/quota và
không phải hard CPU cap. Xem [HTML-ENTITIES.md](HTML-ENTITIES.md).

## Native MCP transport 0.12

`rook mcp` dùng cùng Agent Rust và broker như native NDJSON API. Không có proxy
process hoặc authority mới trong page realm. Native params bắt buộc object trước
Serde để không nhận array cho empty struct. MCP giữ lifecycle/version, bounded
JSON-in-text frame và cùng native refs/quotas; EOF/error drop reaps sessions.
Xem [MCP.md](MCP.md) và benchmark workflow session sống.

## Native focus và keyboard 0.13

Rust Document giữ focused NodeId, native eligibility và revision. Mutation journal
khôi phục focus khi rollback quota. V8 giữ event slots private, native ancestor
path đóng băng trước capture/target/bubble và callback lifecycle không lộ ra page.
Agent/MCP có focus/press_key với cùng ref checks, target được kiểm lại sau handler.
Ở 0.13 chưa có text editing/native form submission; 0.14/0.15 bổ sung các
subset mô tả bên dưới. IME/Tab/trusted gestures vẫn còn thiếu.
Xem [INTERACTION.md](INTERACTION.md) cho scope và hai khác biệt focus với Chrome.

## Native text controls 0.14

Value của text control là UTF-16 Vec ở Rust; getter/setter và setRangeText qua
V8 two-byte strings, không round-trip JSON UTF-8. Selection là code-unit offsets,
có native revision và rollback. User edit baseline được giữ riêng, commit change
trước blur; chỉ tối đa một baseline 65.536 units/document. Snapshot password che
value/selection bằng actual null-namespace type, selector/id/class cũng dựa trên
null-namespace identity.

Controller dùng captured intrinsic iterator/parser, private InputEvent và native
revalidation sau handler. Type string dừng khi focus/editability đổi hoặc có
navigation intent. Caret/forward delete dùng pinned Unicode segmentation; backward
delete có original Rust scalar/emoji rules và static Unicode properties đã pin.
Xem TEXT-CONTROLS.md cho giới hạn, task semantics, nguồn dữ liệu và evidence.

## Native scalar forms 0.15

Form owner, checked/select state, required/custom validation và ordered entries
thuộc Rust. Aggregate owner/radio index tránh quét lặp theo cặp. Wrapper chỉ giữ
private event/FormData slots; broker nhận GET/POST với fixed Content-Type/body
bounds, dùng source origin do broker lưu và kiểm lại mọi redirect. Worker không có file/header authority; cookie authority được bổ sung ở broker0.38. Xem FORMS.md cho snapshot collections, declared Chrome
difference, full validity/HTML5/target/task semantics còn thiếu.

## ES module graph 0.18

Rust owns the per-realm module map, deduplicated resource tokens, URL resolution,
root/defer ordering and async job/promise scheduling. V8 owns compilation, linking,
live bindings, cycles and TLA execution. Final source URLs come from the broker.
The module resolver/import-meta/synthetic JSON callbacks contain three scoped V8 callback-scope
constructions; the runtime denies unsafe outside those three functions. Other
browser-core crates retain forbid; rook-process and rook-channel separately scope
native usage and owned wake ABIs in deny-by-default modules. Global module handles drop before isolate disposal.
See MODULES.md for exact semantics, limits, FFI contract and incomplete policies.

## CSS foundation 0.19

rook-css owns original token/declaration/value processing with no IO/unsafe code.
rook-dom owns native stylesheet matching/cascade/custom-property computation and
bounded document/revision caches. Private CSSOM wrappers call this state through
the existing native DOM bridge; no browser frontend or JS polyfill owns the cascade.
CSSOM writes update null-namespace style attributes and native DOM epochs.
Pending shorthand state stays native when cssText cannot reconstruct it; direct
attribute changes invalidate it. Typed external CSS/import graphs now use the existing bounded broker pool.
Rendering/geometry remain open; see CSS.md and STYLESHEETS.md.

## Typed stylesheet resources 0.20

ResourceKind splits CSS grants from scripts with disjoint token intervals and
independent source accounting. Native worker graph discovery/lifecycle feeds the
existing trusted broker pool; no CSS network/file authority enters the sandbox.
Pending graphs/classic/defer/module/parser blocking and async/load/ref invalidation
are driven by the same idle event loop. The broker keeps the final response CSS
policy and checks each CSS destination before network I/O. The worker receives
only the CSS access flags over the private document channel.
[Stylesheet policy and bounds](STYLESHEETS.md).

## Native virtual CSS context0.21

Session-owned viewport dimensions feed every document through the typed load request.
The AI set_viewport action updates Rust CSS state/revision and the private resize/MQL
controller. Neither page Window properties nor JS prototypes own that environment.
Media matching, conditions and viewport length computation share rook-css code.
No screen probing/pixel buffer/layout authority is introduced. See VIEWPORT.md.

## Font declaration state0.22

Original Rust expands font/variant/synthesis groups, distinguishes specified/computed
values and retains pending shorthand state through attribute serialization/cache
invalidation. No OS font discovery, decoder/shaper or font resource authority is
introduced. MQL matching now retains raw queries separately from CSSOM media text.
See FONTS.md; full renderer/metrics/origin/production gates remain open.

## Font data, shaping and metrics 0.23

rook-font owns bounded Unicode/bidi/script/font run assembly and real unhinted
geometry over five immutable embedded Noto faces. OpenType uses pinned rustybuzz/
ttf-parser; only immutable table parsing is shared within a worker. Native Rust
canvas context state has no file/network or pixel-buffer authority. V8 wrappers
carry private receiver identity and expose measurement-only Canvas2D metrics,
state/save/restore/reset and dimension-triggered resets. Corpus uses the same
verified font bytes in isolated Chrome. See TEXT-METRICS.md for exact scope,
quotas, fallback semantics and remaining layout/paint/full font gates.

## Native normal-flow geometry and vector export 0.24

`rook-layout` owns block/inline formatting, bounded scenes and glyph runs. Native
`geometry::Layout` caches by document identity/revision plus style/viewport epoch;
mutations rebuild lazily. V8 wrappers contain private rect/list snapshots, never
the authoritative scene. Trusted render action dispatch stays in Rust and skips
page-overridden geometry/JSON/prototypes. It exports passive SVG paths from pinned
fonts through bounded gzip/base64 in the existing result cap. The stdlib client
checks schema, expansion, passive XML, document revision and viewport before use.
See [LAYOUT.md](LAYOUT.md) for exact unsupported modes, resource limits and oracle
scope. Prior sections describe component milestones; full geometry/paint/platform,
origin/isolation and production gates remain open.

## Atomic formatting and native intrinsic cache 0.25

A bounded intrinsic pass computes subtree min/preferred inline sizes; native node
IDs cache results within each immutable build. Atomic inline-block subtrees then
use real containing dimensions and join text as indivisible bidi objects. The
last in-flow baseline propagates through blocks and controls the atom's placement;
empty/overflow boxes use the margin-box fallback. Subtrees retain real glyphs/boxes
for trusted export and hit testing. Native DOM/CSS/viewport changes invalidate the
whole scene and its intrinsic cache. No new JS callback, IO, unsafe code or external
dependency is introduced. Overflow shorthand uses the existing native declarations,
variable/cascade/paired computed overflow logic, preserving clip under the current Overflow3 single-axis model. Full layout/paint/security gates
remain active; see LAYOUT.md.

## Native flex formatting0.26

Flex sources preserve actual node IDs, sort stable order-modified items and group
anonymous text. Native intrinsic sizing feeds line collection and a bounded
flexible-length freeze loop. Used main sizes feed the same block/inline formatter;
cross sizing/stretch can reflow descendants. First/last baselines are propagated
without new JS callbacks or mutable page-owned state. Native CSS owns82 properties
and10 shorthands, including flex blockification. See FLEX.md for current limits and
recorded reference differences. No new external dependency or unsafe code.

## Raster images0.27

Typed broker image credits 49..80 deliver strict binary MIME/signature payloads to
the sandbox worker. Original Rust image lifecycle/version state, native intrinsic
replaced boxes and immutable decoded pixels join revision-bound layout/rendering.
Only pinned Rust image0.25.10 PNG/JPEG/GIF/WebP features are enabled. Pixels export
as normalized passive PNG-in-SVG under existing RPC bounds. See [image limits and
owned evidence](IMAGES.md); GUI, responsive/animated/color/EXIF and full
HTML image/flex/paint semantics remain open.

## Native CPU PNG and frame input0.28

The original Rust paint traversal consumes native boxes, immutable decoded RGBA
and typed pinned-font contours, using tiny-skia0.12.0 as a CPU raster backend. PNG
encoding reuses the existing Rust image codec. There is no SVG/OS raster step.
One immutable frame per document is read through bounded chunks; broker handles
bind session/document/capture scope. Revision-checked point activation uses native
layout hit testing and a private MouseEvent subset. See [RASTER.md](RASTER.md) for
resource accounting, reference differences and remaining paint/input/desktop gates.

## Native view projection0.29

Layout scene retains document coordinates. Native per-document Scrolls state and
a revision/view-epoch keyed View cache project rectangles, ancestor clips and
paint/hit targets together. Scrolling reuses layout. Frames privately retain the
view epoch so a camera move rejects old-coordinate activation without changing
DOM revision; immutable frame reads survive. Native pending scroll events and
bounded public Promise<ScrollResult> bookkeeping are separate from page globals.
[SCROLL.md](SCROLL.md) records API, same-config Chrome references, resource bounds,
actual public HTTPS native PNG/scroll smoke and remaining requirements.

## Typed native inline SVG0.30

Rust DOM/CSS builds immutable bounded shape paths, local-use instances, fill/stroke
hits and group opacity. Fractional HTML contexts use the same bounded raster layers
and matching native hit stacking. SVG styles/imports pass through the existing
typed broker; the vector builder has no IO authority. SVG external images, root
transforms, nested viewports and advanced paint remain unsupported. See
[VECTORS.md](VECTORS.md) for exact scope and intermediate-allocation limits.

Checkpoint0.31 adds native current-focus Tab/Shift+Tab, per-press modifiers and
selection extension with CSS/native-identity guards. See [KEYBOARD-NAVIGATION.md](KEYBOARD-NAVIGATION.md)
for the actual API, Chrome transport configuration, lifetime bounds and remaining
focus/platform limitations. The full browser goal remains active.

Checkpoint0.32 adds native form value/state layout/paint, masked passwords,
clipped widget text and pointer focus/Space defaults. See [WIDGETS.md](WIDGETS.md)
for theme/configuration differences, bounds and still unsupported UI. This does
not complete widget/input/paint/platform/security or the full browser goal.

Checkpoint 0.33 adds current native label/control association and cancellable
semantic/point activation with native focus and interactive-descendant guards.
See [LABELS.md](LABELS.md) for actual reference/authority scope and missing APIs.
This does not complete web compatibility, accessibility, production isolation or
the full browser goal.

Checkpoint 0.34 adds build-only embedded V8 code caches for the original DOM,
navigator and Fetch bootstraps. No page/context/DOM/host state is serialized.
See [STARTUP-CACHE.md](STARTUP-CACHE.md) for current A/B, resource tradeoffs and
source fallback scope. The complete browser/security/platform goal stays active.

Checkpoint 0.35 adds native-backed live childNodes/children/labels and static
querySelectorAll NodeList/HTMLCollection views. See [COLLECTIONS.md](COLLECTIONS.md)
for native identity/traversal/allocation/name bounds, actual timer/HTTP workflow,
five explicit Chrome reference differences and remaining interface work.
This does not complete the full browser/security/platform goal.

Checkpoint 0.36 adds native live document.forms/form.elements/RadioNodeList and
select options/selectedOptions, bounded option mutations/index mirrors, plus
private wrapper allocation that avoids public superclass token forwarding.
42 Chrome cases (40 shared),19 actual MCP authority/policy regressions and an
AI fill/radio/timer/POST example are documented in [FORM-COLLECTIONS.md](FORM-COLLECTIONS.md).
Legacy form named access/past names, arbitrary DOM selectedness, full WebIDL,
hard OS/native quotas, sustained fuzz/audit/platform and full goal remain open.

## Web Storage0.37

Broker session vaults hold canonical HTTP(S) origin areas. Only fetched document
provenance grants a current-origin UTF16 mirror; load URL metadata stays opaque.
Ordered generation/sequence-checked deltas persist writes; FIFO Reset replies
revoke old grants before the next document. See [STORAGE.md](STORAGE.md). Worker
process reuse is not OS origin/site isolation, and both areas expire on session
close. Durable cookie/storage profiles and shared-window event delivery remain open.

## Cookie authority 0.38

Broker giữ jar riêng từng AI session và suy ra cookie context từ URL native ở
mỗi HTTP hop. Worker không nhận HttpOnly/Set-Cookie hay quyền chọn origin. Private
document grant dùng chung provenance với Web Storage; document.cookie có RPC
synchronous với generation/token và reply lane riêng. Reset reply thu hồi grant.
96 command slots có bounds cho phép resource deliveries không chặn cookie reply;
không thêm quyền socket/file/process cho worker. Chi tiết [COOKIES.md](COOKIES.md).

## HTML document tree0.39

Original Rust table/template insertion state lives with the document and survives
blocking resource/script suspension. Pending table text flushes at non-text/EOF
boundaries; native foster insertion recomputes the live table/template parent.
Implicit nodes share native mutation/quota/policy hooks, with4M lifetime accounting
credits. Current select parsing uses body rules. Exact scope, WPT source pins and
remaining fragment/HTML5/layout work: [HTML-PARSING.md](HTML-PARSING.md).

## Shared HTML formatting0.40

`rook-dom::formatting` owns the active list, original token snapshots, native
reconstruction and adoption agency. Document and fragment dispatch call the same
borrowed tag/text hooks without cloning ordinary token payloads. Noah signatures
only prefilter exact canonical original-attribute comparisons. List512/token256KiB/
clones1024/work4Mi complement existing parser/tree/DOM/deadline budgets. Native
mutations preserve identity/revision/CSP/inert-script/action policy. See
[FORMATTING.md](FORMATTING.md) for algorithm scope, corpus and remaining gates.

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

Native DOCTYPE and document modes0.43: the tokenizer emits inert name/public/
system/force-quirks data; Rust owns initial mode selection and native node10.
Document mode is immutable after parser choice and inherited by staged fragments.
Selector/CSS/live class matching and p/table behavior share mode. Native pre-insert
hierarchy checks precede detachment; IDs create no DTD/file/network authority.
Private DocumentType factories and existing node/DOM/IPC bounds apply. Broader
HTML5/quirks layout/DOMImplementation/UTF16/platform gates remain open; see
[DOCTYPES.md](DOCTYPES.md).

Checkpoint0.44 adds original Rust tag/comment/bogus/raw-script scans with syntax
recovery, contextual NULL and script escape/double-escape boundaries shared by
document/fragment parsing.16 unmodified WPT trees,71 owned HTTP/Chrome contracts,
18 actual authority probes and a gated AI POST workflow extend R1/R3. Existing
resource bounds apply; full HTML5/PI/encoding/insertion/lifecycle/platform/security
gates remain open. See [TOKENIZER.md](TOKENIZER.md).

Script source lớn dùng typed start/chunk/end trong frame512KiB,32KiB/chunk;
stdin thread ghép source trước main queue, cookie RPC có đường riêng. Native
quota2MiB/file,8MiB/document,8 bulk frame credits và generation/order checks;
AI evaluate64KiB. Đây là accounting/deadline bounds, chưa là hard CPU/RSS.
Xem [SCRIPT-STREAMING.md](SCRIPT-STREAMING.md).

Bootstrap 0.50 dùng ảnh JS build-only có context trống và DOM/Fetch riêng; mọi
isolate cùng process dùng cùng ảnh tương thích read-only heap, cache fallback
cũng được tạo với ảnh đó. Rust host, grants và isolate được tạo mới mỗi trang;
callback riêng gắn qua private one-time context data, proxy Window được gắn lại.
Xem [BOOTSTRAP-SNAPSHOT.md](BOOTSTRAP-SNAPSHOT.md) cho giới hạn/gate.

Broker 0.51 giữ cấu hình Rustls/root Mozilla và kiểm policy/peer trước đây; dùng
Reqwest0.13.5 có bản vá nguồn ba file để bỏ platform verifier không được chọn.
Chế độ mới bắt buộc backend được cấu hình rõ ràng và fail closed nếu thiếu.
Xem [TRANSPORT-TLS.md](TRANSPORT-TLS.md) cho nguồn, native TLS gates và nghĩa
vụ cập nhật bản vá; không suy ra production security hay RAM từ graph.

CLI open 0.52 tạo worker qua launcher sandbox cũ trước document IO; worker chỉ
chuẩn bị platform V8/image trong lúc broker kiểm TLS/origin/redirect/body.
Load mới tạo isolate/context/host/grants, store cookie giữ cùng Arc qua header
và redirect. Session AI bình thường vẫn lazy. Xem
[STARTUP-OVERLAP.md](STARTUP-OVERLAP.md) cho ordering, cleanup, A/B và giới hạn.

Checkpoint 0.53 giữ nguyên implementation Rust của 0.52; công cụ tham chiếu
chạy ngoài product qua MCP stdio, Chrome CDP pipe và Firefox BiDi WebSocket
loopback/profile riêng. Cùng nguồn và output không đồng nghĩa cùng toàn bộ
render/site-isolation work. CPU cộng own/waited-child counters trên cây process,
kiểm identity/inventory và đổi Mach ticks theo timebase; RSS vẫn là sampled sum,
chưa là hard resource isolation. Xem [REFERENCE-BROWSERS.md](REFERENCE-BROWSERS.md).


## Same-document History 0.54

Rust giữ danh sách URL, serialized state và vị trí cuộn của từng document;
V8 dùng ValueSerializer/Deserializer có wire header để clone state. Dữ liệu
state nằm trong worker, không gửi qua IPC. Broker kiểm generation/token/URL
cũ và quyền rewrite URL trước ACK; cookie/resource scope chỉ chuyển URL khi
đã có grant hợp lệ. Reset cho phép ACK metadata cũ đang nằm trước reply trong
FIFO, đồng thời thu hồi resource IO ngay. Reply lỗi thu hồi cả scope tài nguyên.

Mỗi commit metadata làm tăng revision để hết hạn AI refs và frame activation
cũ, kể cả khi script chạy lúc AI không gọi lệnh. PNG chunks đã chụp giữ nguyên
revision và vẫn đọc được theo hợp đồng snapshot bất biến. History chỉ thuộc
một document; chưa có joint/cross-document history hoặc BFCache. Giới hạn
serialized state không phải hard RSS/CPU cap. Xem [HISTORY.md](HISTORY.md).


## Public URL và shared parser 0.55

URL constructor/canParse/parse và component setters chạy parser Rust chung với
broker. Wrapper V8 giữ record riêng cùng URLSearchParams live binding; serialize
query qua codec Rust, commit sau quota checks. Pure URL work không đổi document
metadata hoặc grant. Navigation/History/Fetch/form vẫn kiểm quyền bằng broker.

Nguồn url2.5.9 được giữ đủ19 file gốc, bốn bản gốc của file đã vá và manifest
byte/hash; parser sửa slash/file/opaque/component và ASCII domain theo chuẩn.
Không thêm registry package/parser thứ hai/FFI callback. Toàn bộ data WPT1274ca
và36 API cases có output chuẩn riêng, khác biệt installed references ghi rõ.
Counters URL/object/output và heap JS chưa phải hard native RSS/CPU. Xem
[URL.md](URL.md) cho IO authority, bounds và các phần còn thiếu.

## Startup phase profiling 0.56

`startup-profile` bật lúc build riêng, chỉ ghi tối đa24 fixed-label records/process
qua stderr có bound hiện tại. Bản thường compile bỏ marker/trace; không có switch
cho page hay runtime. Builder pin toàn bộ source/harness và pair chẩn đoán; driver
kiểm180 output/HTTP responses, sequence/PID/timeline. Khoảng thời gian có thể chồng
nhau, wall-clock giữa process chỉ là alignment gần đúng; không lấy trace làm
benchmark win.

Prototype áp policy ở đầu worker có exploratory denial/failure probes nhưng tăng
RSS đo được và thay trusted bootstrap boundary; đã loại khỏi đường chạy chính.
Giữ policy trước exec qua `sandbox-exec`, không thêm native FFI vào workspace.
Patch nghiên cứu không link nằm ở research/startup; toàn bộ observations/outliers
được giữ trong validation. Xem [STARTUP-PROFILE.md](STARTUP-PROFILE.md). Hard quotas,
heap sandbox, release backend/fuzz/audit và toàn bộ gate production vẫn mở.

## Native process resource guard0.57

Broker đọc CPU/RSS/kernel task peak của Child đang sở hữu, poll10ms và kiểm
trước/sau RPC. Budget mỗi worker là30s CPU tích lũy,256MiB RSS/observed peak;
Load/Reset không cấp lại CPU. Kernel peak reset qua exec, nên giữ max đã quan sát,
không suy ra bắt được mọi transient peak. Khi vi phạm hoặc accounting lỗi, broker
kill/reap worker, thu hồi storage/cookie/resource grants và từ chối tái sử dụng.
Tạo grant và chuyển guard sang retired dùng chung lock; normal EOF vẫn drain FIFO.

Một module OS FFI read-only dùng SDK rusage_info_v4(296B)/timebase(8B); C SDK probe
độc lập kiểm offset/size và fork denial dưới cùng profile. Native CPU/memory chạy
ngoài watchdog và không có RPC pending vẫn bị SIGKILL; page HTTP thật tăng filled
ArrayBuffer lúc idle bị dừng, session khác giữ state và fresh session sạch.
Xem [PROCESS-RESOURCES.md](PROCESS-RESOURCES.md).

Đây là sampled per-worker enforcement có scheduling/overshoot/exec gaps; chưa
phải kernel hard RSS, quota cho broker hay toàn browser. Thêm một monitor thread
cho mỗi worker persistent và syscall/locks có chi phí phải đo bằng pair thường.
Full kernel/native/global isolation, heap sandbox, fuzz/audit và release còn mở.
