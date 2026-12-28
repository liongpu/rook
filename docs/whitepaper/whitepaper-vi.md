<div align="center">

# Whitepaper Kỹ thuật Rook 1.0.0

**Trình duyệt Headless viết bằng Rust, cách ly OS Sandbox, thiết kế riêng cho AI Agent**

<p>
  <a href="README.md">English</a> ·
  <b>Tiếng Việt</b> ·
  <a href="whitepaper-zh.md">简体中文</a> ·
  <a href="whitepaper-ja.md">日本語</a> ·
  <a href="whitepaper-ko.md">한국어</a> ·
  <a href="whitepaper-es.md">Español</a>
</p>

<p>
  <a href="../../README-vi.md">README tiếng Việt</a> ·
  <a href="https://github.com/liongpu/rook/releases/tag/v1.0.0">Bản phát hành v1.0.0</a> ·
  <a href="https://glama.ai/mcp/servers/liongpu/rook">Danh mục Glama MCP</a> ·
  <a href="../../SECURITY.md">Chính sách Bảo mật</a>
</p>

</div>

---

## 1. Tóm tắt điều hành

Rook là trình duyệt web headless mã nguồn mở viết bằng Rust tích hợp nhân JavaScript V8, được xây dựng chuyên biệt cho AI agent, các ứng dụng hỗ trợ Model Context Protocol (MCP) và quy trình tự động hóa web. Thay vì bọc trình duyệt desktop nặng nề như Playwright hoặc Puppeteer, Rook đóng gói thành cặp tệp thực thi native gọn nhẹ (`rook` và `rook-worker`), không cần Chromium, WebKit hay Node.js.

Qua 288 lượt chạy đối chiếu chuẩn hóa trên Apple Silicon macOS với đầy đủ OS sandbox và V8 Heap Sandbox được bật, Rook 1.0.0 chỉ dùng **30,4 MiB RAM toàn cây tiến trình** (nhẹ hơn Chrome 159 tới 36 lần và nhẹ hơn Firefox 162 tới 60 lần), đạt độ trễ trung vị **5,06 ms** (thông lượng **240,0 luồng/giây**) và cung cấp **32 công cụ MCP `2025-11-25` gốc** kèm bộ lọc prompt injection dựa trên bố cục thực tế.

Rook phát hành theo giấy phép kép **MIT / Apache-2.0**, có sẵn bản dựng biên dịch trước cho **macOS (`arm64`)**, **Linux (`x86_64`)**, **Windows (`x86_64`)** và **Docker**.

---

## 2. Bối cảnh và Bài toán kỹ thuật

Khi kết nối AI agent với web thông qua trình duyệt desktop truyền thống, đội ngũ kỹ thuật thường gặp bốn nút thắt lớn:

1. **Giới hạn RAM và CPU:** Một cây tiến trình Chromium hoặc Firefox headless thường ngốn từ 1,1 GiB đến 2,3 GiB RAM. Chạy song song 10 tác tử trên laptop hoặc máy chủ VPS nhỏ nhanh chóng dẫn tới hết bộ nhớ.
2. **Prompt injection gián tiếp ẩn trong CSS và Unicode:** Trang web không tin cậy có thể giấu chỉ thị độc hại bằng `opacity: 0`, `font-size: 0`, tọa độ âm ngoài khung nhìn, `clip-path`, `transform: scale(0)` hoặc ký tự Unicode Tag (`U+E0000..=U+E007F`). Bộ cào HTML thô đẩy nguyên văn các chỉ thị ẩn này vào cửa sổ ngữ cảnh của LLM.
3. **Bề mặt tấn công lên máy chủ:** Duyệt URL không tin cậy trong môi trường thiếu cô lập dễ phát sinh lỗi SSRF vào `localhost`, mạng nội bộ RFC1918 và dịch vụ metadata đám mây (`169.254.169.254`), rò rỉ thư mục cookie dạng văn bản thuần, hoặc leo thang từ lỗ hổng JS engine.
4. **Chuỗi công cụ rời rạc:** Lập trình viên phải lắp ghép Node.js/Python, Playwright, hàng trăm MB nhị phân trình duyệt, MCP wrapper rời, thư viện chuyển Markdown và công cụ xuất PDF riêng.

---

## 3. Kiến trúc 2 tiến trình (Broker / Worker)

Rook tách biệt cứng ranh giới tin cậy giữa tầng chính sách và tầng thực thi nội dung web thành hai tiến trình hệ điều hành độc lập:

<div align="center">
  <img src="../assets/architecture.svg" alt="Kiến trúc 2 tiến trình broker và sandboxed worker của Rook" width="100%" />
</div>

### 3.1. Tiến trình Broker tin cậy (`rook`)
- Vận hành CLI, warm daemon cục bộ (Unix domain socket `0600`) và máy chủ MCP stdio `2025-11-25` gốc.
- Kiểm soát chính sách mạng, chuỗi chuyển hướng HTTP và định tuyến proxy (HTTP CONNECT, SOCKS5, SOCKS5H).
- Quản lý hồ sơ đăng nhập bền vững mã hóa bằng **AES-256-GCM** (tệp quyền `0600`, chỉ giải mã bên trong broker).
- Đóng toàn bộ file descriptor kế thừa lớn hơn `stderr` trước khi khởi chạy worker.

### 3.2. Tiến trình Worker bị cô lập (`rook-worker`)
- Chạy nhân web thuần Rust: bộ phân tích HTML5, DOM, CSS cascade, động cơ bố cục Flexbox/Grid, cây trợ năng ARIA, bộ trích xuất Markdown/Metadata sạch và trình tạo PDF 1.4 vector không thư viện ngoài.
- Thực thi JavaScript trong **V8 isolate** có bật **V8 Heap Sandbox**.
- Không có quyền đọc/ghi hệ thống tệp tùy ý, không được mở socket mạng trực tiếp và không được sinh tiến trình con.

### 3.3. Đóng gói đa nền tảng
- **macOS (`arm64`):** Cặp binary gọn (~24,1 MB nén) tích hợp Seatbelt và V8 Heap Sandbox.
- **Linux (`x86_64`):** Cặp binary gọn (~26,5 MB nén) chỉ liên kết động với `libc.so.6` và `libm.so.6`, không phụ thuộc X11, Wayland hay GTK.
- **Windows (`x86_64`):** Cặp binary native (~24,5 MB nén) tích hợp Win32 AppContainer, Job Object và `BCryptGenRandom`.
- **Sạch đường dẫn biên dịch:** Sử dụng `--remap-path-prefix` và kiểm tra nhị phân đảm bảo không lọt đường dẫn máy build.

---

## 4. Mô hình bảo mật đa lớp

Rook coi mọi trang web đều có thể chứa mã độc và áp dụng cơ chế phòng thủ chiều sâu trên cả ba hệ điều hành.

### 4.1. Sandbox cấp hệ điều hành

| Hệ điều hành | Cơ chế cô lập tiến trình `rook-worker` | Bộ phép thử chủ động (`rook sandbox-check`) |
| :--- | :--- | :---: |
| **macOS** | Seatbelt (`sandbox-exec`) chặn tệp, socket trực tiếp và tiến trình con + **V8 Heap Sandbox**. | **25 / 25 đạt** |
| **Linux** | **Landlock LSM** (`chdir("/")`, bỏ wildcard `/proc/self`) + **`seccomp-bpf`** chặn `io_uring`, `bpf`, `userfaultfd`, `perf_event_open`, `memfd_create`, `unshare`, `setns`, `process_vm_readv/writev`, `keyctl`, `kexec_*`, socket options và diệt toàn bộ syscall `x32` ABI (`nr >= 0x4000_0000` -> `SECCOMP_RET_KILL_PROCESS`) + đóng `/proc/self/fd` > 2. | **24 / 24 đạt** |
| **Windows** | **AppContainer** không quyền (zero-capability) + **Job Object** (`ActiveProcessLimit=1`, `KILL_ON_JOB_CLOSE`, `UILIMIT_ALL`) + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` + **Exploit Mitigation Policy** (DEP, SEHOP, Heap Terminate, Bottom-Up và High-Entropy ASLR, Strict Handle Checks, Extension Point Disable, Image Load No Remote / No Low Label). | **24 / 24 đạt** |

### 4.2. Chống SSRF và tấn công giao thức HTTP
- Worker bị tước quyền mở socket; mọi kết nối mạng phải đi qua broker.
- `Policy::validate_proxy_target()` kiểm tra đích kết nối trên cả yêu cầu trực tiếp, redirect và từng chặng `--proxy`, chặn `localhost`, loopback (`127.0.0.0/8`, `::1`, `::ffff:127.0.0.1`), dải mạng nội bộ RFC1918, CGNAT, tên miền `.local`/`.internal` và cloud metadata (`169.254.169.254`).
- Tầng HTTP CONNECT và HTTP/1.1 áp dụng kiểm tra token RFC 9110 và loại bỏ ký tự `CR`/`LF`/`NUL` để ngăn CRLF injection và HTTP request smuggling.

### 4.3. Bảo vệ dữ liệu cục bộ và Daemon
- Hồ sơ bền vững (`--profile`) mã hóa **AES-256-GCM**, quyền `0600`, từ chối symlink và dùng `O_EXCL` kèm hậu tố ngẫu nhiên 16 ký tự hex để chống TOCTOU.
- Warm daemon ép quyền thư mục socket `0700` riêng chủ sở hữu trước khi `bind()` và từ chối đích symlink.

---

## 5. Bộ lọc Prompt Injection theo bố cục thực tế

<div align="center">
  <img src="../assets/anti-prompt-injection.svg" alt="Quy trình lọc prompt injection theo bố cục của Rook" width="100%" />
</div>

Nhờ tự tính toán CSS cascade và hình học hộp Flexbox/Grid bằng Rust trước khi xuất Markdown hoặc cây ARIA, Rook phân biệt chính xác văn bản hiển thị với người dùng thay vì đọc mù DOM thô. Sáu nhóm kỹ thuật giấu chữ bị loại bỏ tự động:

1. **Ẩn hiển thị:** `display: none`, `visibility: hidden`, `opacity: 0`.
2. **Kích thước 0 hoặc bị cắt xén:** `font-size: 0`, chiều rộng/cao 0, `clip-path`, `clip`, `transform: scale(0)`.
3. **Đẩy ra ngoài màn hình:** Tọa độ âm nằm ngoài viewport.
4. **Vùng ngữ nghĩa không hiển thị:** `aria-hidden="true"`, thẻ `<template>`, chú thích HTML.
5. **Ngụy trang trùng màu chữ và màu nền.**
6. **Ký tự Unicode tàng hình:** Khối Unicode Tag (`U+E0000..=U+E007F`), ký tự Bidi override (`U+202A..=U+202E`, `U+2066..=U+2069`) và ký tự zero-width.

---

## 6. Kết quả Benchmark 5 Trình duyệt

<div align="center">
  <img src="../assets/benchmark-4-browsers.svg" alt="Đối chiếu benchmark Rook với Firefox 162, Chrome 159, Opera 142 và Apple Safari 27.3.1" width="100%" />
</div>

### 6.1. Bộ phép đo chuẩn hóa trên Apple Silicon macOS

Cả năm trình duyệt được đo trên 6 luồng HTTP cục bộ giống hệt nhau gồm CSS cascade (`cascade-3`, `cascade-1539`), truy vấn thuộc tính DOM (`inventory-3`, `inventory-195`) và `MutationObserver` (`observer-3`, `observer-195`). Mỗi trình duyệt chạy **288 lượt** (15 lần đo độ trễ, 3 lần đo bộ nhớ RSS và 3 lô thông lượng 10 lượt cho từng luồng), tính tổng CPU và RSS của toàn bộ cây tiến trình. Rook bật đầy đủ `sandbox-exec` và V8 Heap Sandbox trong mọi lượt đo.

| Trình duyệt | Giao thức | Độ chính xác | p50 trung vị | p95 trung vị | CPU toàn cây | RAM toàn cây (RSS) | Thông lượng |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Strict Sandbox)* | Native MCP | **288 / 288** | **5,06 ms** | **6,31 ms** | **4,92 ms** | **30,4 MiB** | **240,0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9,34 ms *(1,8x)* | 16,20 ms *(2,6x)* | 23,86 ms *(4,8x)* | 1.824,8 MiB *(60x)* | 128,1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10,62 ms *(2,1x)* | 14,06 ms *(2,2x)* | 25,38 ms *(5,2x)* | 1.090,0 MiB *(36x)* | 124,4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12,62 ms *(2,5x)* | 17,94 ms *(2,8x)* | 36,91 ms *(7,5x)* | 2.279,0 MiB *(75x)* | 91,7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22,55 ms *(4,5x)* | 37,66 ms *(6,0x)* | 50,00 ms *(10,2x)* | 307,5 MiB *(10,1x)* | 39,2 wf/s |

> Ghi chú về Safari 27.3.1: Safari không có chế độ headless nên `safaridriver` điều khiển một cửa sổ WebKit hiển thị qua W3C WebDriver; mức RSS của Safari cộng gộp `Safari.app`, `safaridriver` và các tiến trình phụ `com.apple.WebKit.*`.

### 6.2. Ma trận kiểm chứng tự động

| Hạng mục kiểm thử | Kết quả |
| :--- | :--- |
| Bộ test Rust release (`--locked --features rook-worker/v8-heap-sandbox`) | **533 / 533 đạt** |
| `cargo clippy --workspace --all-targets -- -D warnings` & `cargo fmt --check` | **0 cảnh báo** |
| Bộ tích hợp end-to-end (`scripts/check_next_level.py`) | **115 / 115 đạt** |
| Tương thích ngược MCP `2024-11-05` (`scripts/check_mcp.py`) | **65 / 65 đạt** |
| Bộ kiểm thử Fetch, CORS, Abort và Quota (`scripts/check_fetch.py`) | **42 / 42 đạt** |
| Fuzzing đối kháng đa crate (DOM, CSS, Layout, A11y, Markdown, PDF) | **500 / 500 (0 crash)** |
| Kiểm tra trực tiếp qua Docker trên Glama (`protocolVersion: 2025-11-25`) | **32 / 32 công cụ đạt** |

---

## 7. Năng lực cho AI Agent & Cài đặt nhanh

### 7.1. 32 công cụ MCP gốc (`rook mcp`)
Rook cài đặt trực tiếp chuẩn MCP `2025-11-25` qua stdio không phụ thuộc bên ngoài, chia thành 5 nhóm:

1. **Phiên & Điều hướng:** `rook_session_create`, `rook_session_close`, `rook_navigate`, `rook_open_frame`, `rook_history`, `rook_load`, `rook_set_viewport`, `rook_scroll`, `rook_wait`.
2. **Cây ARIA & Tương tác:** `rook_inspect_a11y` (trả về mã ref trực tiếp `e1`, `e2`, ...), `rook_click`, `rook_click_at`, `rook_fill`, `rook_focus`, `rook_press_key`, `rook_type_text`, `rook_select_text`, `rook_select_option`, `rook_hover`.
3. **Trích xuất dữ liệu sạch:** `rook_extract_markdown`, `rook_extract_metadata` (Open Graph, JSON-LD, feeds), `rook_extract`, `rook_snapshot`, `rook_evaluate`.
4. **Kết xuất hình ảnh & PDF Vector:** `rook_render_png`, `rook_read_png`, `rook_render_svg`, `rook_render_pdf` (PDF 1.4 vector gốc).
5. **Chính sách mạng & Chẩn đoán:** `rook_set_request_policy`, `rook_console_logs`, `rook_network_log`, `rook_diagnose` (phân loại lỗi 403/429, thiếu JS và gợi ý cấu hình tương thích).

Ngoài MCP, Rook tích hợp **Warm CLI Daemon** (`5,64 - 6,20 ms` p50), SDK cho **Python** và **TypeScript**, hỗ trợ HTTP/SOCKS5 proxy và hồ sơ tương thích trình duyệt.

### 7.2. Cài đặt nhanh

**macOS / Linux:**
```bash
curl -fsSL https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.sh | sh
rook sandbox-check
rook fetch https://example.com --markdown
```

**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.ps1 | iex
rook sandbox-check
```

**Cấu hình MCP Client (Claude Desktop, Cursor, Windsurf):**
```json
{
  "mcpServers": {
    "rook": {
      "command": "rook",
      "args": ["mcp"]
    }
  }
}
```

---

## 8. Đánh đổi kỹ thuật và Lộ trình

Rook tập trung vào duyệt web cho AI agent, trích xuất nội dung sạch, điền biểu mẫu và thực thi DOM/JavaScript an toàn. Dự án không đặt mục tiêu thay thế trình duyệt desktop cho phát video DRM, đồ họa WebGL/WebGPU phức tạp, tiện ích mở rộng Chrome hay kiểm thử pixel giao diện phụ thuộc GPU compositor. Trong những trường hợp đó, Playwright + Chromium vẫn là lựa chọn phù hợp.

**Lộ trình từ `v1.0.1` trở đi:**
- Kho cài đặt Homebrew chính thức cho macOS và Linux.
- Bản phát hành biên dịch sẵn cho Linux `arm64`.
- Mở rộng độ tương thích CSS/DOM theo phản hồi thực tế từ cộng đồng.

**Mã nguồn:** https://github.com/liongpu/rook · **Giấy phép:** MIT / Apache-2.0
