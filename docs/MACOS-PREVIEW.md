# Gói preview macOS Apple Silicon

`Rook.app` chứa hai chương trình headless tại `Contents/MacOS`. Gọi `rook` từ
Terminal hoặc cấu hình đường dẫn đó làm MCP command. Broker tìm `rook-worker`
đi kèm bundle, chạy worker qua sandbox macOS rồi trao đổi qua IPC. File Mach-O
của cặp strict có deployment target macOS 13.0. Kiểm tra runtime hiện dùng máy
Apple Silicon đang chạy các phép thử của repo.

## Tạo và xác minh ZIP

Chạy từ gốc repo trên Apple Silicon với Python 3.11 trở lên, Git và Apple Command Line
Tools. Đầu vào là cặp thực thi strict cùng báo cáo đã ghim SHA-256 của cặp đó.
Ví dụ dùng checkpoint `2ab5b1d` đã qua kiểm tra.

```sh
python3 scripts/package_macos.py build \
  --rook target/history-scroll-strict/release/rook \
  --checkpoint reports/history-scroll/checkpoint.json \
  --output target/macos-preview/Rook-0.61.0-macos-arm64-2ab5b1d-preview.zip
```

Lệnh in JSON chứa `archive.sha256` để lưu ngoài ZIP. Lệnh `verify` đối chiếu
digest được giữ riêng, giải nén vào thư mục tạm và kiểm tra cấu trúc bundle,
chữ ký lồng nhau, entitlement và các thư viện động. Dùng digest từ kết quả tạo
gói đã xác minh. Tool mở và kiểm tra code seal trong bước `verify` mà không chạy
mã trong ZIP.

```sh
python3 scripts/package_macos.py verify \
  target/macos-preview/Rook-0.61.0-macos-arm64-2ab5b1d-preview.zip \
  --sha256 "$ROOK_PREVIEW_SHA256"
```

Báo cáo strict mới đặt SHA-256 của cặp thực thi trong `release_pair`, còn
`runtime.json` nằm cạnh `checkpoint.json` và được ghim trong `reports_sha256`.
Packager đọc version và notices từ đúng commit đã ghi. Trên máy có checkout
chứa commit nguồn, thêm `--checkpoint reports/history-scroll/checkpoint.json`
vào lệnh `verify` để đối chiếu metadata đã ký với báo cáo và cặp thực thi gốc.
Gói preview và báo cáo strict định dạng cũ tiếp tục được hỗ trợ.

Gói mới ghi danh sách cổng kiểm tra runtime lấy từ checkpoint vào
`Contents/Resources/preview.json` đã niêm phong. `verify --checkpoint` đối
chiếu danh sách này với báo cáo gốc. Khi checkpoint có
`worker_rust_heap_enforced`, bản đã giải nén phải xác nhận giới hạn cấp phát
Rust của chính worker đã ký trước khi packager xuất ZIP.

## Danh mục dependency và notice

`scripts/release_notices.py` đọc đồ thị dependency thường của hai executable
cho `aarch64-apple-darwin` với V8 heap sandbox, kèm log Cargo JSON của chính lần
build tạo ra cặp strict. Script đối chiếu từng gói registry với SHA-256 trong
`Cargo.lock`. Tài liệu đính kèm gồm notice của gói Rust, notice lấy từ nguồn
V8, ICU và LLVM đã ghim, cùng tài liệu thư viện chuẩn của toolchain. Kết quả
là `inventory.json` và thư mục `texts/` có tên file là SHA-256 nội dung.
[Đồ thị Cargo theo target](https://doc.rust-lang.org/cargo/commands/cargo-tree.html)

```sh
python3 -B scripts/release_notices.py \
  --checkpoint reports/release-notices/runtime-checkpoint.json \
  --cargo-build-log reports/release-notices/cargo-build.jsonl \
  --rustc "$(rustup which rustc)" \
  --output target/macos-preview/dependency-notices-2ab5b1d
```

Truyền `--dependency-notices target/macos-preview/dependency-notices-2ab5b1d`
cho `package_macos.py build` để ký kèm danh mục. Packager từ chối danh mục của
cặp thực thi khác, kể cả khi cùng commit nhưng worker được build lại với digest
khác. `verify` và updater TUF đối chiếu manifest, tập file và SHA-256 của từng
notice trong bundle. Danh mục này phục vụ rà soát phát hành. Phân tích đầy đủ
thành phần native được liên kết và duyệt nghĩa vụ giấy phép vẫn là các bước
trước khi phân phối công khai.

## Kiểm tra bundle đã đóng gói

Tool kiểm tra runtime của bản đã giải nén trước khi công bố ZIP, từ chối đầu
ra đã tồn tại và lấy notices, license đã lưu và `Cargo.lock` từ commit tạo cặp
thực thi. Bundle niêm phong cả metadata nguồn và worker. Hardened Runtime áp
dụng cho cả hai chương trình. Worker có `com.apple.security.cs.allow-jit` để
chạy V8; broker không có entitlement. Worker vẫn chịu sandbox dùng `sandbox-exec`
và kiểm tra quota hiện có. [Vị trí code lồng nhau](https://developer.apple.com/library/archive/technotes/tn2206/_index.html) · [Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime) · [Quyền JIT](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.allow-jit)

Sau khi xác minh checksum, có thể giải nén bằng công cụ macOS vào một thư mục
mới. Hai lệnh dưới chạy trực tiếp từ bundle đã giải nén.

```sh
mkdir -p target/macos-preview/installed
ditto -x -k target/macos-preview/Rook-0.61.0-macos-arm64-2ab5b1d-preview.zip target/macos-preview/installed
target/macos-preview/installed/Rook.app/Contents/MacOS/rook sandbox-check
target/macos-preview/installed/Rook.app/Contents/MacOS/rook mcp
```

`scripts/check_macos_preview.py` dùng ZIP đã ghim để chạy kiểm tra native runtime,
MCP và Fetch từ đường dẫn cài thử ngoài checkout. Harness cũng kiểm tra gói đổi
digest, worker đổi byte và metadata bị sửa sau khi ký. Thêm `--checkpoint` để
thử từ chối báo cáo khác, và `--history-scroll` để chạy nhất quán các bài kiểm
tra khôi phục cuộn từ cặp đã giải nén.
Thêm `--form-selectors` để kiểm tra trạng thái điều khiển form qua MCP từ
bundle sau giải nén.

Chữ ký ad-hoc kiểm tra tính toàn vẹn của bundle đã tạo. Digest ngoài ZIP xác
định đúng bản preview đã được kiểm thử. Tool [cập nhật preview qua HTTPS](PREVIEW-UPDATES.md)
có thể dùng ZIP này làm target TUF. Phát hành công khai còn cần danh tính
Developer ID, notarization, bộ thông báo giấy phép đầy đủ và vận hành kho cập nhật.
Preview phục vụ kiểm tra cục bộ. [Notarization trước khi phân phối](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

## Preview `aef6edc`

ZIP `Rook-0.61.0-macos-arm64-aef6edc-preview.zip` chứa cặp strict và danh mục
137 gói Rust. Bản đã giải nén vượt 25 cổng sandbox, mở trang Web APIs của MDN
và bấm sang tài liệu `XMLHttpRequest` qua MCP. Harness cài từ ZIP cũ, cập nhật
qua TUF, đổi root và từ chối ZIP bỏ cổng heap dù metadata hợp lệ và số phát
hành cao hơn. Báo cáo và SHA-256 lưu tại `reports/preview-worker-heap/summary.json`.

Trên cùng chuỗi năm redirect HTTP/1.1 và cùng DOM đích, hai lượt đo ở mức không
thêm trễ cho p50 3,03-3,17 ms với Rook từ ZIP và 4,42-4,82 ms với Obscura
v0.2.9. RAM đỉnh lấy mẫu toàn cây tiến trình là 27,33-27,64 MiB với Rook và
24,22-24,70 MiB với Obscura trong cùng bài.

## Preview `0739d45`

ZIP `Rook-0.61.0-macos-arm64-0739d45-preview.zip` chứa bản hỗ trợ selector
trạng thái form và notices của 137 gói Rust. Bundle đã qua 18 kiểm tra sau
giải nén và 36 kiểm tra nâng cấp TUF qua HTTPS cục bộ từ preview `aef6edc`.
Sau khi đổi root, updater từ chối gói cũ bỏ cổng giới hạn heap Rust dù
gói có chữ ký TUF hợp lệ và số phát hành cao hơn. Bundle đang dùng vẫn
qua các kiểm tra sandbox, khôi phục cuộn và thao tác form qua MCP.

Trên form có thêm 192 radio, hai lượt đo cùng tác vụ cho p50 3,57-3,61 ms
ở Rook từ ZIP và 4,61-4,78 ms ở Obscura v0.2.9. RSS cộng toàn cây tiến trình
của Rook cao hơn 4,3-4,7 MiB. SHA-256, kết quả duyệt web công khai, p95, CPU
và throughput nằm trong `reports/preview-form-selectors/summary.json`.
