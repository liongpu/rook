# Cập nhật preview macOS qua HTTPS

Client cài `Rook.app` từ kho The Update Framework (TUF). Danh tính nhà phát
hành bắt đầu từ file `root.json` và SHA-256 được cấp riêng theo kênh tin cậy.
Client xác minh các role root, timestamp, snapshot và targets trước khi dùng
digest đã ký để kiểm tra ZIP. Sau đó nó giải nén và kiểm tra code seal, Hardened
Runtime và quyền JIT của bundle. [Đặc tả TUF](https://theupdateframework.github.io/specification/latest/)

Trước khi kích hoạt, client chạy `sandbox-check` từ bundle vừa xác minh trong
thư mục tạm riêng. Phép thử có deadline 30 giây và giới hạn báo cáo 16 KiB.
Bản cài đang dùng tiếp tục hoạt động khi bản mới không qua kiểm tra. Lần cài
thành công ghi số cổng kiểm tra trong `sandbox_checks`.

Client lấy các cổng bắt buộc từ manifest niêm phong trong ZIP đã xác thực.
Gói cũ dùng bộ cổng cơ sở. Khi bản cài đã xác nhận thêm
`worker_rust_heap_enforced`, bản tiếp theo phải giữ cổng này và worker phải
vượt phép thử giới hạn Rust. Tăng số phát hành hoặc đổi khóa ký TUF vẫn giữ
yêu cầu đã ghi của bản cài.

`current` trỏ vào một thư mục phiên bản. Client giữ khóa cục bộ khi staging
và kích hoạt. Trước khi chuyển `current` bằng rename nguyên tử trên cùng volume,
updater gọi `fsync` cho các file và thư mục của bản đã xác minh, rồi đồng bộ
thư mục `releases`. Sau bước chuyển, updater đồng bộ thư mục cài đặt. Nếu
đồng bộ cuối thất bại, lần chạy lại kiểm tra bản đã kích hoạt và thử đồng bộ
lại trước khi trả `already-current`. [Giao diện đồng bộ của Darwin](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/fsync.2.html)

Khi tiến trình dừng trước bước chuyển, `current` giữ nguyên. Lần chạy sau
dọn thư mục staging riêng bị bỏ lại dưới `releases/.install-*` khi đang giữ
khóa, rồi kiểm tra ZIP và bản đã staging theo metadata hiện tại. Số phát hành
đã ký tăng độc lập với phiên bản hiển thị như `0.61.0`. Client từ chối số phát
hành thấp hơn và từ chối dùng lại cùng số cho một ZIP khác.

## Chuẩn bị công cụ

Chạy trên Apple Silicon với CPython 3.12 và Apple Command Line Tools. Môi trường
cập nhật tách riêng khỏi chương trình Rook. File requirements ghim URL và hash
của wheel TUF và các dependency. ZIP Rook vẫn chỉ chứa bản thực thi và tài liệu
đi kèm của bundle.

```sh
python3 -m venv target/preview-update-env
target/preview-update-env/bin/python -m pip install --require-hashes --only-binary=:all: \
  -r build/preview-update-requirements.txt
```

## Tạo kho preview

`new-root` tạo bốn khóa Ed25519 riêng cho bốn role. Chọn một thư mục khóa riêng
của nhà phát hành. Lưu khóa bí mật tại nơi quản lý khóa, kể cả `root.pem` để
dùng khi cần đổi root. Cấp file `root.json` công khai cùng digest in ra từ lệnh
này cho máy cài qua một kênh độc lập.

```sh
target/preview-update-env/bin/python scripts/publish_macos_preview.py new-root \
  --keys "$ROOK_PREVIEW_KEYS"
```

`publish` đọc khóa targets, snapshot và timestamp. Nó kiểm tra ZIP và chữ ký
macOS trước khi ký metadata cho một thư mục kho mới. Đăng `metadata/` và
`targets/` lên cùng một endpoint HTTPS. Mỗi lần phát hành dùng số mới lớn hơn số
trước. `ROOK_PREVIEW_SHA256` là digest ghi trong kết quả đóng gói preview.

```sh
target/preview-update-env/bin/python scripts/publish_macos_preview.py publish \
  --keys "$ROOK_PREVIEW_KEYS" --root "$ROOK_PREVIEW_KEYS/root.json" \
  --archive target/macos-preview/Rook-0.61.0-macos-arm64-preview.zip \
  --sha256 "$ROOK_PREVIEW_SHA256" --sequence 1 \
  --output target/preview-repository-1
```

## Cài và cập nhật

Khởi tạo một thư mục cài mới. Dùng root và digest đã nhận riêng, sau đó gọi
`apply` với địa chỉ HTTPS của kho.

```sh
target/preview-update-env/bin/python scripts/update_macos_preview.py init \
  --state target/rook-preview-install --trusted-root "$ROOK_TRUSTED_ROOT" \
  --root-sha256 "$ROOK_TRUSTED_ROOT_SHA256"
target/preview-update-env/bin/python scripts/update_macos_preview.py apply \
  --state target/rook-preview-install --repository "$ROOK_PREVIEW_REPOSITORY"
target/rook-preview-install/current/Rook.app/Contents/MacOS/rook mcp
```

Client dùng CA công khai từ wheel `certifi` đã ghim. Kho nội bộ có thể dùng
`--ca-file` để thêm CA riêng. Client từ chối redirect và kiểm tra chữ ký TUF
ngay cả khi kết nối HTTPS đã thành công. Mỗi lần chạy dùng thời gian UTC của
máy để kiểm tra hạn metadata. [Client TUF](https://theupdateframework.readthedocs.io/en/stable/api/tuf.ngclient.updater.html)

Harness `scripts/check_macos_preview_update.py` nâng cấp giữa hai ZIP chứa hai
bản worker khác nhau qua máy chủ HTTPS cục bộ. Nó kiểm tra chữ ký sai, ZIP
bị sửa, metadata hết hạn, phát lại và hạ phiên bản, chạy song song, gián đoạn
trước kích hoạt và đổi root cần chữ ký của cả khóa cũ lẫn khóa mới. Bản được
kích hoạt chạy lại `sandbox-check` và thực hiện điều hướng, bấm nút, trích xuất
qua MCP. Khóa ký thử và CA thử chỉ tồn tại trong thư mục tạm.

Gói từ checkpoint `2ab5b1d` có thể chạy thêm `--history-scroll` để kiểm tra
nút Quay lại khôi phục đúng vị trí cuộn trên bản vừa được updater kích hoạt.
Phép thử sử dụng cùng bundle đã qua kiểm tra chữ ký và TUF.

Thêm `--worker-rust-heap` khi chạy harness với một ZIP cũ và một ZIP có cổng
heap để kiểm tra nâng cấp, kết quả runtime thiếu cổng, và gói cũ được ký lại
với số phát hành cao hơn sau khi đổi root.

Khi gói đang dùng đã có cổng heap, truyền thêm `--weaker` với ZIP cũ hơn
để thử trường hợp gỡ cổng. `--form-selectors` chạy ca form bằng MCP trực tiếp
từ bundle vừa kích hoạt. Ca này chờ checkbox đổi trạng thái, thử tham chiếu
đã hết hạn, từ chối nút bị tắt và bấm nút hợp lệ trong legend đầu tiên.

Thư mục cài thuộc tài khoản đang chạy updater. Kiểm tra ngắt quy trình xác
nhận chuyển phiên bản nguyên tử trên volume cục bộ. Bản preview vẫn có chữ ký
macOS ad-hoc. Phát hành chính thức còn cần Developer ID, notarization, kho
HTTPS do nhà phát hành vận hành, provisioning root và quy trình quản lý khóa
phát hành. Client cập nhật hiện chạy theo lệnh.

## Phát hành production cho macOS

Dùng bundle ID của dự án, Team ID của nhà phát hành, fingerprint của chứng
chỉ **Developer ID Application** và Keychain profile đã cấu hình cho
`notarytool`. Bản strict phải có checkpoint cho đủ các cổng runtime và
thông báo giấy phép khớp cặp binary. Công cụ ký worker và ứng dụng bằng
Hardened Runtime và secure timestamp, gửi ZIP tạm cho Apple, rồi gắn
ticket vào ứng dụng khi Apple chấp nhận. ZIP cuối cùng chỉ được xuất sau
khi giải nén lại, xác minh ticket, kiểm tra chữ ký và chạy `sandbox-check`.
[Quy trình notarization của Apple](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)

~~~sh
target/preview-update-env/bin/python -B scripts/package_macos.py build \
  --rook target/rook-stall-strict/release/rook --checkpoint "$ROOK_CHECKPOINT" \
  --dependency-notices "$ROOK_DEPENDENCY_NOTICES" --output "$ROOK_RELEASE_ZIP" \
  --team-id "$ROOK_TEAM_ID" --bundle-id "$ROOK_BUNDLE_ID" \
  --signing-identity "$ROOK_DEVELOPER_ID_FINGERPRINT" --notary-profile "$ROOK_NOTARY_PROFILE"
~~~

Giữ ID Apple trả về trong kết quả đóng gói để xem log của lần notarization.
Dùng SHA-256 của **ZIP cuối cùng** khi công bố. Khởi tạo root TUF, kho HTTPS
và thư mục cài production riêng. Cấp root, SHA-256, Team ID và bundle ID
qua kênh tin cậy của nhà phát hành.

~~~sh
target/preview-update-env/bin/python -B scripts/publish_macos_preview.py publish \
  --keys "$ROOK_RELEASE_KEYS" --root "$ROOK_RELEASE_ROOT" \
  --archive "$ROOK_RELEASE_ZIP" --sha256 "$ROOK_RELEASE_SHA256" \
  --sequence "$ROOK_RELEASE_SEQUENCE" --output "$ROOK_RELEASE_REPOSITORY" \
  --team-id "$ROOK_TEAM_ID" --bundle-id "$ROOK_BUNDLE_ID"

target/preview-update-env/bin/python -B scripts/update_macos_preview.py init \
  --state "$ROOK_PRODUCTION_STATE" --trusted-root "$ROOK_TRUSTED_ROOT" \
  --root-sha256 "$ROOK_TRUSTED_ROOT_SHA256" \
  --team-id "$ROOK_TEAM_ID" --bundle-id "$ROOK_BUNDLE_ID"

target/preview-update-env/bin/python -B scripts/update_macos_preview.py apply \
  --state "$ROOK_PRODUCTION_STATE" --repository "$ROOK_PRODUCTION_REPOSITORY_URL"
~~~

Trình cập nhật lấy phiên bản production từ target riêng. Team ID và bundle
ID đã ghim phải khớp metadata TUF và app đã ký. Trước khi kích hoạt, client
xác minh chuỗi Developer ID, timestamp, Hardened Runtime, entitlements,
ticket và các cổng runtime bắt buộc.
[Yêu cầu chữ ký Developer ID](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)
