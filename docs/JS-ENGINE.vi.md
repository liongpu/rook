# Quyết định: V8 cho Rook

Ngày 14/12/2026, user chốt V8 cho JS, tự viết browser core bằng Rust. Quyết định
này thay lựa chọn tự viết JS engine trước đó. Interpreter cũ vẫn được bảo toàn
ở `research/rook-js`, không có fallback âm thầm trong runtime chính.

`rook-runtime` pin Rusty V8 `=158.1.0`, V8 15.8.62.23-rusty, pointer compression.
Archive upstream chưa có V8 heap sandbox; source build/validation là gate riêng.
Broker không link V8. Worker được broker đặt trong macOS OS sandbox deny-default.
Cold CLI tạo worker/isolate mới; AI session giữ worker/realm qua nhiều action,
nhưng navigation luôn drop realm và tạo isolate mới.

Host bindings hiện có console, Rust DOM/query/mutation, event wrappers, lifecycle,
URL resolution và pending navigation. Không có Node/Deno file/network APIs.
Classic inline/external/defer scripts và Promise/queueMicrotask hoạt động; timer
pump có bounds và monotonic clock. Classic async/dynamic scripts và idle timer/
script I/O loop đã có. Fetch Request/body/headers/preflight có Promise và Response; full module policies, full Fetch/
XHR, V8 platform foreground tasks và nhiều Web APIs chưa có. V8 chỉ giải quyết
JS/Wasm, không tự cung cấp HTML, browser semantics, network hay rendering.

Rust browser core đã có HTML/DOM subset, resumable classic/defer loading, bounded
HTTP broker gồm scalar form POST/Fetch POST và native timer queue. Còn phải xây
full HTML5/WebIDL/CSS/layout/render, async/network-origin-cookie-storage model,
site separation, platform/UI/update. Không sửa/fork V8 nếu chưa có nhu cầu đo được.
Update engine/bindings cùng archive hash và regression tests; version pin không
thay quy trình cập nhật bảo mật. Hard native/RSS/CPU controls vẫn chưa đạt.

### Bản build có V8 heap sandbox trên macOS arm64

`sh scripts/build.sh --heap-sandbox` dùng Xcode đầy đủ và build V8 từ mã nguồn
đã ghim. Trình chuẩn bị bổ sung dữ liệu ICU, mã V8 và bộ Rust của Chromium
bằng các nguồn có SHA-256 trong `build/v8-heap-sandbox.json`. Với archive Rust
do Gitiles tạo, pin SHA-256 bao gồm đường dẫn, quyền thực thi và nội dung
từng file. Cây file đã được đối chiếu với Git tree ở revision đã ghim.
Trình build áp dụng bản vá quota cho V8 và lưu archive, Rust bindings và
header bộ cấp phát từ cùng một build với manifest. Công cụ build Chromium
lấy các bộ công cụ theo revision trong V8 đã ghim. Probe biên dịch với
`build/v8-heap-probe.Cargo.lock` để giữ nguyên các dependency Rust đã xác minh.

Worker xác nhận cấu hình từ V8 đã link và yêu cầu V8 khởi tạo ở chế độ nghiêm
ngặt trước khi thực thi JavaScript. `rook sandbox-check` báo
`v8_heap_sandbox_enforced: true` khi worker trong sandbox macOS khởi tạo được.
`python3 scripts/check_runtime.py target/release/rook --require-heap-sandbox`
kiểm tra cờ này cùng JavaScript, WebAssembly và sandbox macOS.
Heap sandbox cô lập bộ nhớ của V8 trong tiến trình và dùng cùng lớp sandbox
macOS của worker. Giới hạn bộ nhớ vật lý và CPU vẫn là các gate riêng.

Nguồn upstream:
[V8 embedding](https://v8.dev/docs/embed),
[Rusty V8](https://github.com/denoland/rusty_v8),
[V8 security](https://chromium.googlesource.com/v8/v8/+/refs/heads/main/SECURITY.md).

CSP conservative mode disables V8 context string code generation and Wasm
compilation; trusted client Script::compile evaluation remains an explicit API.
Explicit microtask checkpoints run before restoring currentScript, as verified
against HTML processing rules and the installed Chrome correctness reference.
