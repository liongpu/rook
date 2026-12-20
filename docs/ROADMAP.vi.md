Checkpoint notice lấy dependency theo bản strict macOS arm64 và ghim nội dung
giấy phép vào ZIP cùng cặp thực thi. [Cách tạo danh mục](MACOS-PREVIEW.md#danh-mục-dependency-và-notice).

Checkpoint đóng gói preview nối cặp strict của checkpoint hiện hành với ZIP
macOS và trình cập nhật TUF. Tùy chọn `verify --checkpoint` đối chiếu commit,
phiên bản và digest cặp thực thi đã ghi trong bundle. [Cách tái lập](MACOS-PREVIEW.md#tạo-và-xác-minh-zip).

Checkpoint lịch sử AI khôi phục hai trục cuộn của viewport sau khi tải lại đúng
địa chỉ GET đã lưu. Rook đọc offset native khi đóng trang cũ, áp dụng theo kích
thước tài liệu mới và tôn trọng chế độ `manual`. [Kiểm tra và phạm vi](HISTORY.md#root-scroll-restoration).

Checkpoint lịch sử tài liệu AI thêm `rook_history` để xem vị trí phiên và đi
lùi hoặc tiến giữa tài liệu HTTP/HTTPS. Broker tải mới mỗi trang được mở lại,
tạo realm mới và giữ riêng lịch sử từng phiên. [Hợp đồng và kiểm tra](HISTORY.md#ai-document-history).

Checkpoint mở phiên AI nhận `url` ngay trong `session.create`. Rook dùng lại
worker bootstrap có sandbox và tải trang đầu ngay khi broker có thể gửi HTTP.
Worker, cookie, storage và ref vẫn thuộc riêng từng phiên. Ca mở lỗi trả lại
slot và thu hồi worker. [Cách chạy kiểm tra và benchmark](STARTUP-OVERLAP.md#initial-ai-navigation).

Checkpoint Grid tách min-content khỏi chiều rộng thực dùng của ô nhập
và phần tử thay thế có chiều rộng phần trăm. Trên MDN Intersection Observer
API, ô lọc sidebar nằm gọn trong cột và cách nội dung 8 px. Rook nhận focus
qua click từ PNG và nhập `Intersection` vào ô trong shadow DOM bằng API
bàn phím. Fixture giữ riêng các kết quả khác nhau giữa Rook, Chrome và Firefox
ở phép chuyển kích thước tối thiểu qua tỉ lệ nội tại.
[Xem phạm vi CSS Grid](LAYOUT.md#css-grid-layout).

Checkpoint bảng dùng viền gộp trong bộ layout Rust. Rook giải quyết viền
chung giữa cell và các thành phần của bảng, tính nửa độ dày vào hình học và
vẽ các cạnh trong PNG. CSS cascade giữ danh sách rule khớp theo từng node
để giảm chi phí dựng trang có nhiều stylesheet. Xem [hình học bảng](LAYOUT.md#html-table-layout).
Bản heap sandbox đã tải trang MDN Intersection Observer API qua HTTPS,
chụp đầu trang và dùng lệnh scroll của AI để chụp bảng 12 hàng tại viewport
1280×720. Phép kiểm tra dựng layout qua truy vấn geometry trước khi chụp.


Checkpoint selector Rust dùng chung cho CSS, DOM và thao tác chờ của AI.
Rook hỗ trợ `:is()`, `:where()` và `:not()` với selector con, hậu duệ và
hai loại sibling. Quá trình match giữ giới hạn công việc và dùng index riêng
cho từng scope stylesheet. Fixture kiểm tra kết quả DOM, cascade, cập nhật
sau khi đổi thứ tự node và pixel của SVG mask trên Rook, Chrome và Firefox.

DOM hỗ trợ `matches()`, `closest()`, alias `webkitMatchesSelector()`
và `:scope` trong truy vấn phần tử và tài liệu. `closest()` chọn phần tử
gần nhất theo chuỗi tổ tiên và giữ phần tử ban đầu làm tham chiếu cho
`:scope`. Bộ so khớp dùng chuỗi cây DOM hiện tại, giữ ranh giới shadow DOM
và hỗ trợ phần tử rời. Selector sai cú pháp trả `SyntaxError`. Ánh xạ tiền tố
từ CSS `@namespace` còn mở.
[DOM Standard](https://dom.spec.whatwg.org/#dom-element-closest),
[Selectors Level 4](https://www.w3.org/TR/selectors-4/#scope-pseudo).

`:scope > ...` dùng trực tiếp phần tử tham chiếu cho bước so khớp đầu.
Truy vấn này trên `DocumentFragment` hoặc `ShadowRoot` trả danh sách rỗng
như hai bản Chrome và Firefox đã ghim. Fixture dùng cả thao tác bấm native
qua MCP để kiểm tra event delegation qua `closest()`.

Trong tác vụ tải danh mục 195 nút và gọi `matches()`, `closest()` cùng
truy vấn `:scope`, tối ưu giảm p50 từ 7,93-8,03 ms xuống 6,54-6,57 ms khi
đo A/B hai thứ tự. So với Obscura v0.2.9 trên cùng đầu ra, Rook có p50 thấp
hơn trong cả hai lượt và p95 cao hơn ở kích cỡ 195 nút. Báo cáo
`reports/scoped-selectors/summary.json` có CPU, RAM toàn cây tiến trình,
throughput, số ca đúng, kiểm thử sandbox và kết quả MDN qua MCP.

Rook hỗ trợ `:nth-child()`, `:nth-last-child()`, các bộ chọn cùng loại
và cú pháp lọc `of …` trong CSS, DOM và MCP. Bộ so khớp lập chỉ mục thứ tự
anh em theo cây, namespace và tên phần tử khi cần, rồi dùng lại kết quả
trong lượt so khớp. Fixture kiểm tra công thức tăng/giảm, vị trí sau đột biến
DOM, specificity của bộ lọc và thao tác native trên hàng được chọn. Công thức
được giới hạn ở số nguyên có dấu 64 bit. Chrome đã ghim trả tập rỗng cho
`:nth-child(1 of ::before)`. Rook và Firefox báo lỗi cú pháp theo ngữ pháp
`<complex-real-selector-list>`. [Selectors Level 4](https://www.w3.org/TR/selectors-4/#child-index),
[CSS Syntax 3](https://www.w3.org/TR/css-syntax-3/#anb).

Chrome, Firefox và Rook cho kết quả theo ma trận 224 công thức ở hai trạng
thái của fixture. Obscura v0.2.9 trả tập rỗng trong ca lọc hàng bằng
`odd of .eligible`. Benchmark dùng cùng tác vụ tải bảng, lấy hàng lẻ bằng
`:nth-child(odd)`, xóa hàng đầu rồi truy vấn lại. Với 198 hàng, p50 ở hai
lượt là 3,67-3,74 ms cho Rook và 5,13-5,32 ms cho Obscura. Rook dùng thêm
5,4-6,3 MiB RSS cộng trên cây tiến trình. Báo cáo
`reports/positional-selectors/summary.json` ghi cả p95, CPU, throughput,
kết quả AI trên fixture và truy vấn vị trí trên MDN.

### Escape trong selector CSS

Selector của stylesheet, DOM và MCP dùng chung CSS tokenizer Rust. Token giữ
ranh giới giữa escape hex, khoảng trắng và combinator. ID, class, tên phần tử
và pseudo hỗ trợ Unicode, escape trực tiếp và escape hex. Style nhận chuỗi
selector gốc để giữ khoảng trắng sau escape. Giới hạn selector 1.024 byte,
16 nhóm, 32 phần và tám cấp block áp dụng trước khi so khớp cây. V8 cung cấp
`CSS.escape()` theo CSSOM. [CSS Syntax](https://drafts.csswg.org/css-syntax/#consume-name),
[CSSOM](https://drafts.csswg.org/cssom/#serialize-an-identifier).

Rook, Chrome 159.0.8154.108 và Firefox 162.0.1 chạy 35 truy vấn, 13 ca
`CSS.escape()` và các kiểm tra cascade, `matches()` và `closest()`. Với
SVG `linearGradient`, Chrome trong phép thử khớp cả selector tên viết thường
qua escape. Rook và Firefox chỉ khớp đúng kiểu chữ. AI đã chờ và trích xuất
`class pathlib.Path(*pathsegments)` qua `dt#pathlib\.Path` trên tài liệu
Python thật, với script trang tắt. [Tài liệu Python](https://docs.python.org/3/library/pathlib.html#pathlib.Path).

Trong phép thử `CSS.escape()` động, Obscura v0.2.9 giữ nguyên dấu `:` và `.`
trong hai định danh được thử, khiến đầu ra lệch. Bài đo dùng cùng HTML,
cùng hai lệnh MCP, cùng selector đã có escape và cùng kết quả trước/sau khi
đổi class. Với 195 mục, cả hai engine đạt 86/86 tác vụ mỗi lượt. Rook có p50
3,71-3,94 ms và p95 4,72-6,06 ms. Obscura có p50 5,25-5,52 ms và p95
6,56-7,57 ms. Rook dùng thêm 4,30-4,75 MiB RSS toàn cây tiến trình. Trong
A/B với Rook cũ trên bài 198 hàng `:nth-child`, p50 của hai bản nằm trong
3,34-3,47 ms và p95 của bản mới tăng 0,19-0,31 ms. Số đúng, lỗi, CPU, RSS,
throughput và cấu hình ở `reports/escaped-selectors/summary.json`.

Rook hỗ trợ `:enabled`, `:disabled`, `:checked`, `:indeterminate`,
`:default`, `:required` và `:optional` cho các phần tử HTML native. CSS
và DOM dùng chung trạng thái form, kể cả nhóm radio, option mặc định và
form owner. Kết quả trạng thái theo cây được dùng lại trong một lượt truy
vấn hoặc cascade. MCP cho phép thao tác với control hợp lệ trong legend
đầu tiên của fieldset đã tắt. Kiểm tra tham chiếu cũ và thao tác với nút
bị tắt vẫn diễn ra ở đường chạy native. Các selector kiểm tra tính hợp lệ
của dữ liệu form và form-associated custom element còn mở.
[HTML Standard](https://html.spec.whatwg.org/multipage/semantics-other.html#pseudo-classes).

Bộ chọn `:has()` dùng chung cho DOM, CSS và API AI. Nó hỗ trợ hậu duệ,
con trực tiếp, anh em liền kề và các anh em đứng sau, kể cả chuỗi nhiều
quan hệ và danh sách nhánh. Bộ so khớp tính tập phần tử neo từ cuối mỗi
nhánh, dùng lại trong lượt truy vấn và tính chi phí vào giới hạn selector
hiện có. Fixture kiểm tra specificity, cập nhật sau khi thuộc tính thay
đổi và phạm vi shadow DOM. Quy tắc `:host:has(> .inside)` khớp trong Rook
và bản Chrome đã ghim. Firefox đã ghim giữ màu từ quy tắc `:host`.
Ca có `:host(.hot)` trong nhánh `:is()` bên trong `:has()` đổi màu khi
thêm lớp `hot` vào host trên cả ba engine.
[Selectors Level 4](https://www.w3.org/TR/selectors-4/#relational),
[ca kiểm thử WPT về :host()](https://github.com/web-platform-tests/wpt/blob/master/css/selectors/invalidation/host-pseudo-class-in-has.html).

Benchmark danh mục dùng cùng tài liệu HTTP và cùng đoạn JavaScript để truy vấn
`:has()` trước và sau khi đổi thuộc tính. Rook và Obscura v0.2.9 đều trả đúng
kết quả trong 86 tác vụ cho mỗi cấu hình và mỗi thứ tự chạy. Với 195 thẻ,
p50 qua hai lượt là 3,34-3,45 ms ở Rook và 4,92-5,09 ms ở Obscura. Rook dùng
thêm 2,4-4,0 MiB RSS cộng trên cây tiến trình ở cấu hình này. Báo cáo
`reports/relational-selectors/summary.json` ghi p95, CPU, RSS, throughput,
ma trận 400 tổ hợp selector ở hai trạng thái, fuzz ASan và lần trích xuất
tiêu đề MDN qua MCP.

Bộ chọn thuộc tính dùng chung phép khớp `=`, `~=`, `|=`, `^=`, `$=` và
`*=` cho CSS, DOM và API AI. Rook hỗ trợ cờ ASCII `i` và `s`, quy tắc mặc
định của HTML, escape trong khối thuộc tính và cú pháp namespace rỗng hoặc
wildcard. Phép tìm chuỗi con không phân biệt hoa thường tính trước bảng tiền
tố để quét giá trị theo thời gian tuyến tính trong giới hạn công việc của
selector. Fixture kiểm tra DOM, màu CSS sau cập nhật thuộc tính và kết quả
của `rook_wait` và `rook_extract`.
[Cú pháp Selectors Level 4](https://www.w3.org/TR/selectors-4/#attribute-selectors).

Trên fixture này Firefox chấp nhận cờ `s`, còn Chrome báo lỗi cú pháp.
Obscura v0.2.9 trả đúng các phép truy vấn hợp lệ trong fixture, giữ màu chữ
đen sau cập nhật và trả danh sách rỗng cho ba truy vấn sai cú pháp. Phép đo
hiệu năng dùng tác vụ chung gồm năm redirect HTTP và một trang đích, kiểm tra
cùng kết quả và lượt GET. Với máy chủ cục bộ trả ngay, p50 của hai lượt đo là
2,92-3,15 ms ở Rook và 4,33-4,70 ms ở Obscura. RSS cộng trên cây tiến trình
của Rook cao hơn khoảng 2,8-3,1 MiB. Dữ liệu từng lượt, gồm cả cấu hình trễ
25 ms, nằm trong `reports/attribute-selectors/`.

Checkpoint0.61 adds native clone/adoption/document ownership, real cloned-form AI
POST, and the private guarded worker bootstrap with overlapping broker Fetch.
The final27-task benchmark preserves26 previous tasks/42 HTTP pins. See
[CLONING.md](CLONING.md) and [PROCESS-RESOURCES.md](PROCESS-RESOURCES.md).

Checkpoint0.60 adds native dataset/DOMStringMap,61 explicit three-engine cases,
27 authority gates,2048 deterministic names, and a measured8192-node capacity
with exact-boundary AI actions/recovery. Adds a shared dataset workload while
preserving25 prior tasks/41 HTTP pins. See [DATASET.md](DATASET.md).

Checkpoint0.59 fixes finite document-wait reports while the parser awaits CSS;
keeps command/resource authority and cumulative loading bounds. Adds actual slow
resource/lifecycle Chrome references, deadline/stale-ref/session recovery, and
GET-only Rust/Python/GNU reading plus a native tutorial link click. Remaining site
failures and historical diagnostics stay explicit. See [LOADING-WAIT.md](LOADING-WAIT.md).

# Lộ trình Rook

Hướng đã chốt: V8 + Rust browser core. Goal trong thread đang active; checkpoint
0.61 không có nghĩa hoàn tất browser hoặc đã vượt Obscura trên mọi cách dùng.

| Mốc | Điều kiện | Trạng thái 17/12/2026 |
| --- | --- | --- |
| R0 | Isolated V8, timeout/IPC, broker không link V8 | Có trên macOS; production isolation còn thiếu |
| R1 | HTML/DOM Rust, inline/external/defer scripts đọc/sửa cây | Có full character-reference table/decoder trong bounded HTML subset, namespace/SVG/MathML/fragment/template/variadic mutation APIs, native clone/adoption/owner identity và declared Chrome differences; có outer document phases, scripting flags, table/template/adoption/Ruby và inert frameset fragments;12 nguồn body/context mới chạy634 scripting settings, full HTML5/WPT chưa đạt |
| R2 | Network, TLS/origin, redirect/DNS, cookies/storage, event loop | Có GET/SSRF/TLS/CORS/SRI, native scalar form GET/POST, idle timer/script IO và Fetch Request/body/headers/preflight với document-local cache; static/dynamic ES modules/TLA đã có; có import maps/JSON modules; Web Storage tạm theo origin/session đã có; cookie jar Rust tạm với HttpOnly/SameSite/CHIPS/PSL và credentials include đã có; durable profiles/shared windows/full origin chưa có |
| R3 | AI session/navigation/snapshot/click/fill/wait/extract, stale refs | Có native NDJSON/MCP stdio APIs và cách ly realm; có focus/UTF-16 typing/selection subset; có native Tab/Shift+Tab và modifier/selection subset; finite native wait trên macOS có FIFO/FD/Fetch/ref gates; specialized input/IME/full focus scopes/gesture/agent-world cần mở rộng |
| R4 | CSS/layout, fonts/images, hit testing/screenshot/reftests | Đã có Rust inline CSS/token/declaration/cascade/variables và CSSOM subset; có external CSS/@import qua typed broker và native viewport units/media/MQL/AI resize; có font shorthand/reset metadata, font Noto có pin/OFL, Rust shaping/metrics qua measurement-only Canvas2D và [OpenType trong layout](FONTS.md#opentype-features-in-layout); có normal-flow block/inline/atomic layout, chia đoạn inline quanh block, intrinsic size cache, DOMRect/hit subset và SVG outline export; có native flex, [CSS Grid](LAYOUT.md#css-grid-layout), [layout bảng HTML](LAYOUT.md#html-table-layout) và raster-image decode/DOM/replaced sizing subset; có CPU PNG từ native scene, frame/chunk và point activation APIs; có root/nested scroll, [định vị absolute/fixed](LAYOUT.md#positioned-layout-and-paint), ancestor rectangular clips và view-epoch hit/paint subset; full layout/paint, web fonts và GUI còn mở |
| R5 | Hard quotas, heap sandbox build, production OS backends, fuzz/audit | Có V8 heap sandbox strict trên macOS arm64, giới hạn CPU/RSS từng worker, [trần RSS mẫu 512 MiB cho các worker cùng broker](PROCESS-RESOURCES.md#aggregate-worker-rss-per-broker) và [fuzz sanitizer cho HTML/DOM và IPC worker](NATIVE-FUZZ.md). Hard RSS, quota CPU/heap của broker, fuzz dài hạn và kiểm toán vẫn mở |
| R6 | Equal-output cold/warm/concurrency/corpus benchmark với Obscura | Corpus cold CLI đã mở lên27 tác vụ, Chrome oracle mười sáu task và 60 fragment cases; có warm version A/B, có sáu shared warm MCP profiles gồm native POST và mười capability diagnostics: selection/typing, Request POST/preflight/cache, import-map/JSON/SRI và inline/external CSS cascade và font metadata/normal-flow geometry/atomic-inline/flex geometry và raster-image decode; concurrency/corpus rộng còn thiếu |
| R7 | SPA/iframe/workers/media/graphics, WPT, Firefox/Chrome parity | Có native same-document History/Location, public URL/live params, [animation frame và đồng hồ document](ANIMATION-FRAMES.md), [IntersectionObserver cho viewport và vùng cuộn lồng nhau](INTERSECTION-OBSERVER.md), và [hình học iframe trong trang cha](LAYOUT.md#frame-boxes-in-the-parent-document). AI có lịch sử tài liệu HTTP/HTTPS và [phiên iframe riêng](IFRAME-SESSIONS.md). PNG trang cha vẽ iframe đã mở, chuyển cú bấm sang phiên con và đồng bộ viewport con theo khung. Rook tự tải iframe đủ điều kiện, hỗ trợ iframe lồng nhau trong giới hạn bốn phiên và lazy theo viewport của khung trực tiếp. Iframe eager phát sự kiện load trước window load trong phiên quản lý. Broker có thể tải HTML và chạy script iframe sớm khi parser trang gốc chờ script ngoài hoặc stylesheet. Cha và iframe gắn phiên có thể gửi postMessage qua broker, giữ riêng DOM và đối chiếu origin khi giao. Joint History API, tải sớm từ mọi tầng, broad SPA/workers/media/full graphics và browser parity chưa đạt |
| R8 | Desktop/platform, signing/updates/notices, independent review | Chưa đạt |

Tiếp tục theo bằng chứng: tăng correctness/compatibility, async/external scripts và
origin policy, benchmark session tương đương rồi tối ưu overhead/allocations.
Security là xuyên suốt; không thay correctness hoặc cách ly bằng số marketing.
Không tự đặt deadline hoàn thiện Firefox/Chrome parity khi chưa đủ bằng chứng.

Checkpoint0.30: native inline SVG paths/strokes/local-use, CSS paint cascade,
precise shape hit/geometry, bounded HTML/SVG opacity groups and actual public
HTTPS native PNG/scroll smoke. Owned references/authority probes and a fourth
Rook-only native capture profile supplement common Obscura measurement; no
comparative renderer win is inferred. Full SVG/CSS/GUI, broad website fidelity,
hard quotas/audit/fuzz/update and all full-goal gates remain open.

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

Checkpoint0.37 adds broker-owned ephemeral origin/session Web Storage, bounded
UTF16 mirrors/deltas and actual no-grant/replay/post-reset worker IPC probes.
See [STORAGE.md](STORAGE.md) for the HTTP/HTTPS/AI workflow evidence and remaining
durable cookie profiles, shared-context windows/events and site-isolation work.

Checkpoint0.38 adds context-private Rust HTTP cookies and bounded document.cookie
RPC, HttpOnly/SameSite/CHIPS with pinned ICANN/PRIVATE PSL and credentialed Fetch.
Owned AI sign-in/API/logout and actual HTTP/HTTPS evidence are in [COOKIES.md](COOKIES.md).
Full production/browser goal stays active.

Checkpoint0.39 advances document tree construction with table/template states and
script-aware foster locations. Entire pinned WPT table corpus19/19 plus28 owned
outputs match Chrome. Fragment convergence, formatting/adoption, complete tokenizer,
table layout and production gates remain open; see [HTML-PARSING.md](HTML-PARSING.md).

Checkpoint0.40 shares original active-formatting/adoption machinery across document
and fragments, with immutable token attributes, bounded work/clones/retained
snapshots,130 Chrome tree cases and27 actual authority/quota checks. See
[FORMATTING.md](FORMATTING.md). Structural builder convergence, full tokenizer,
doctype/quirks/parser form ownership, broad conformance and production gates
remain necessary; the full goal stays active.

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

Checkpoint0.43 adds bounded native DOCTYPE states, DocumentType/compatMode and
no-quirks/quirks/limited-quirks mode selection. Native ID/class selectors, CSS,
live class queries and document/fragment p-table handling use mode;37 complete
pinned WPT trees,118 owned HTTP/Chrome contracts,17 actual authority probes and
a legacy AI POST workflow extend R1/R3. Full HTML5, quirks layout and production
gates remain open. See [DOCTYPES.md](DOCTYPES.md).

Checkpoint0.44 adds original Rust tag/comment/bogus/raw-script scans with syntax
recovery, contextual NULL and script escape/double-escape boundaries shared by
document/fragment parsing.16 unmodified WPT trees,71 owned HTTP/Chrome contracts,
18 actual authority probes and a gated AI POST workflow extend R1/R3. Existing
resource bounds apply; full HTML5/PI/encoding/insertion/lifecycle/platform/security
gates remain open. See [TOKENIZER.md](TOKENIZER.md).

Checkpoint0.45 adds outer document/head/body/after-body/frameset phases with lazy
root visibility, preserved head pointer and EOF/LF recovery. Native PI node7 and
fixed per-session scripting mode have owned HTTP/Chrome and authority evidence.
Frames are DOM only; no frame contexts/IO/rendering.236 upstream+36 owned cases
include one quota rejection and one explicit installed-Chrome constructor
difference, with270 shared outputs. See DOCUMENT-TREE.md. No milestone or full
goal is completed by this checkpoint.

Checkpoint0.46 shares Ruby implied-end/reconstruction rules between document and
fragment parsing and implements inert frameset-context fragments. All327 source
cases run in634 requested script settings, including46 fragment settings;31 owned
cases bring665 shared Chrome outputs.18 MCP authority/recovery probes,8,000
successful malformed native parses and an actual AI POST extend R1/R3. Ruby layout,
frame contexts/IO, full fragment/body/encoding/HTML5 and production remain open.
See [BODY-PARSING.md](BODY-PARSING.md); full goal stays active.

Checkpoint0.47: giải mã byte HTTP bằng BOM/header/meta, codec Rust đã pin, charset
native readonly và URL/form output encoding. Có326 ca HTTP/228 nhãn WHATWG,
324 output chung Chrome,40 ca wire form,28 authority probes và AI legacy POST.
Hai khác biệt duplicate meta giữ riêng.5.000 malformed byte samples là smoke.
Tiếp tục streaming/parser restart/document.write, full body/fragment/HTML,
resource charset, browser parity và các gate hard isolation/fuzz/audit/release.
Goal hoàn thiện vẫn active; số đo mới và giới hạn ở VALIDATION.md/ENCODING.md.

Checkpoint0.48: native classic/module/JSON/CSS/import byte selection, riêng
prepared fallback và broker-selected stylesheet environment. SRI dùng byte trước
character decoding; encoded/decoded source cùng64KiB.141 owned HTTP graphs,
140 shared Chrome outputs,34 MCP policy/recovery checks và actual AI POST.
One controlled Chrome pending child URL decoding difference stays nonshared;
serialized/distinct URL controls are shared. Codec pin0.8.44/alloc reused.
Full CSSOM/cache/cycle/scheduling/HTTP cache, HTML/frames/desktop, hard process
limits, sustained fuzz/audit and signed distribution/update remain open.

Checkpoint 0.49: bounded script IPC với source2MiB/file,8MiB/page,32KiB chunks,
8 bulk credits và cookie/control lane. Frame512KiB/source AI64KiB giữ nguyên.
12 actual HTTP outputs chung Chrome,9 native probes, pinned upstream Lodash và
AI form POST. Full compatibility, hard native isolation, fuzz/audit/release còn mở.

Kết quả đo 0.49: p50 tốt hơn cả hai lượt trên 3/6 profile chung; 0/6 đồng thời
thắng p50/p95/throughput cả hai lượt. RSS toàn cây process cao hơn 6/6 mỗi lượt;
cold 0/14 có p50 tốt hơn. Fresh-realm A/B chậm hơn ở sample hiện tại, chưa có
bằng chứng nguyên nhân. Giữ goal active và tiếp tục điều tra/tối ưu hiệu năng.

Checkpoint 0.50: giảm công việc bootstrap lặp bằng ảnh JS build-only, giữ isolate
/Rust host mới, callback/grant theo realm hiện tại, tương thích shared heap của
V8 bằng cùng ảnh cho tất cả isolate. 4 gate Rust và 21 actual MCP checks bổ sung;
benchmark freeze và hai lượt Obscura độc lập vẫn bắt buộc. Fuzz/audit/hard
CPU/RSS và release/update chưa hoàn thành.

Kết quả 0.50 đã đo: fresh-realm A/B p50 1.692 -> 1.180 ms,
p95 1.946 -> 1.330 ms. 4/6 profile chung thắng p50/p95/throughput cả
hai lượt độc lập; RSS vẫn cao hơn 6/6 mỗi lượt, cold 0/14 có p50 tốt hơn.
Giữ goal active; tiếp tục điều tra RAM, form-timer/keyboard-timer và mở rộng
compatibility, hard isolation, fuzz/audit, desktop/release theo goal đầy đủ.

Checkpoint 0.51: giữ nguyên TLS/root broker, loại nhánh platform verifier không
dùng bằng nguồn Reqwest0.13.5 có pin và bản vá ba file. Hai gate Rust kiểm năm
ca chứng chỉ/TLS, gate nguồn offline và graph/linkage macOS. Xem
[TRANSPORT-TLS.md](TRANSPORT-TLS.md). Hard isolation, compatibility, fuzz/audit
và release/update vẫn là điều kiện của goal đầy đủ.

Kết quả 0.51 đã chốt: RSS toàn cây thấp hơn và CPU thấp hơn ở6/6 profile chung
trong cả hai lượt độc lập.5/6 profile đồng thời tốt hơn p50/p95/throughput;
keyboard-timer còn thua p95/throughput. Cold start vẫn 0/14 có p50 tốt hơn.
295 Rust tests,143 lệnh kiểm tra và ba public workflows qua. Giữ goal active;
tiếp tục cold-start, keyboard-timer, compatibility và các gate production.

Kết quả 0.52: 295 Rust tests, 144 lệnh kiểm tra và ba public workflows qua.
Hai lượt warm: 6/6 profile chung tốt hơn p50/p95/throughput/CPU/RSS; đây là
quan sát theo scope, không quy nguyên nhân warm keyboard cho thay đổi CLI.
Cold vẫn 0/14 thắng p50. A/B header trễ 25/100 ms có p50 52,0 -> 39,6 và
141,2 -> 118,4 ms, RSS peak tăng 0,36/0,28 MiB; session AI trống giữ mức RSS
chẩn đoán cũ sau sửa prototype. Goal đầy đủ vẫn active; tiếp tục compatibility,
đối chiếu browser và hard isolation/fuzz/audit/desktop/release.


Checkpoint 0.54: History/Location giữ realm/DOM khi đổi route, V8 clone state
và broker kiểm URL/token/grant trước commit. AI refs và frame activation cũ
hết hạn khi metadata đổi, kể cả lúc idle. Reset drain chỉ cho metadata ACK
trước reply, không khôi phục resource IO. R7 tiếp tục với cross-document
history, public URL/WebIDL, task scheduling, framework compatibility và các
gate isolation/fuzz/release còn thiếu. Xem [HISTORY.md](HISTORY.md).


Checkpoint0.55 adds public URL/linked SearchParams with a shared canonical Rust
parser and all1274 pinned upstream data cases,36 additional API cases and24
native authority/quota checks. 306 Cargo tests,156 functional commands and51 post-clean checks pass. Two full
reference runs retain12,750 correct workflows and mixed/coverage exclusions. Original24 tasks/40 HTTP body pins remain intact.
See [URL.md](URL.md). R7 still needs cross-document traversal/state/reload/BFCache,
task-source fidelity, frames and real framework coverage. Shared-parser changes
also require all existing broker/TLS/CORS/resource/encoding regression gates.


Checkpoint0.56 adds a separate source-matched compile-time startup-profile pair.
180 owned traces/outputs pass; the normal pair contains no trace marker. Native
worker-side activation was rejected as default after exploratory RSS/latency and
bootstrap-boundary review; original pre-exec deny-default sandbox remains. Both
reference runs retain25 equal-output tasks/41 required HTTP bodies,12,750 correct
workflows and150 clean browser/profile exits. No isolated optimization, broad
browser or production-security claim. See [STARTUP-PROFILE.md](STARTUP-PROFILE.md).
Hard resource/heap sandbox, sustained fuzz/audit and release/compatibility gates
remain open; the full goal stays active.

Checkpoint0.57 adds broker-owned sampled lifetime CPU/RSS/observed task-peak
budgets for every launched worker, including idle native work and page
ArrayBuffers. Default30 CPU seconds/256MiB/10ms, fixed outside page/client
control; Reset/Load preserves CPU, and retirement revokes grants before future
Load. Independent SDK ABI/native fork checks, actual native kill cases and
normal-page isolation gates cover the current macOS backend. Monitor overhead,
sampling/exec gaps, atomic kernel limits and broker/global quotas remain open.
See [PROCESS-RESOURCES.md](PROCESS-RESOURCES.md). R5 and the full goal are active.

Checkpoint0.58 adds a finite native timer for explicit broker waits on macOS,
including AI selectors and navigation completion. One owned queue/two fixed IDs,
mutex-ordered bounded FIFO, no new thread/IO grant/QoS/global setting; ordinary
background receives remain unchanged.329 Rust tests/163 commands/56 post-clean
gates pass. Two warm runs show lower p50/p95/CPU and higher throughput6/6 shared
profiles; strict lower RSS5/6 with one tie. Cold still0/15 lower p50. Reference
25-task results remain scoped, not browser parity. A historical unexplained
startup mismatch and Chrome teardown failures stay retained/open after successful
targeted reproductions; the Chrome null-root readiness helper was fixed without
relaxing output/exit/count gates. See [PRECISE-WAIT.md](PRECISE-WAIT.md). Broad real
sites, concurrency, hard resources, sustained fuzz/audit and release gates remain.
