<div align="center">

<img src="docs/assets/rook-hero.png" alt="Rook: Trình duyệt Rust cách ly OS sandbox cho AI Agent" width="100%" />

<p>
 <img src="https://img.shields.io/badge/Core-Rust-F3F4F6?style=flat-square&labelColor=FFFFFF&color=111827" alt="Rust Core" />
 <img src="https://img.shields.io/badge/JS%2FWasm-V8%20Heap%20Sandbox-EFF6FF?style=flat-square&labelColor=FFFFFF&color=1A73E8" alt="V8 Heap Sandbox" />
 <img src="https://img.shields.io/badge/MCP-2025--11--25%20%C2%B7%2032%20Tools-ECFDF5?style=flat-square&labelColor=FFFFFF&color=059669" alt="MCP 2025-11-25" />
 <img src="https://img.shields.io/badge/Tests-533%20Rust%20%C2%B7%20115%20E2E-F3F4F6?style=flat-square&labelColor=FFFFFF&color=374151" alt="Tests" />
 <img src="https://img.shields.io/badge/Sandbox-25%2F25%20Probes-ECFDF5?style=flat-square&labelColor=FFFFFF&color=059669" alt="Sandbox Probes" />
 <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-F3F4F6?style=flat-square&labelColor=FFFFFF&color=374151" alt="MIT License" /></a>
 <a href="https://glama.ai/mcp/servers/liongpu/rook"><img src="https://img.shields.io/badge/Glama-MCP%20Verified-EFF6FF?style=flat-square&labelColor=FFFFFF&color=1A73E8" alt="Glama MCP Verified" /></a>
 <a href="https://www.tensorblock.co/mcp/servers/github-liongpu-rook-0cde146f"><img src="https://img.shields.io/badge/TensorBlock-MCP%20Indexed-F3F4F6?style=flat-square&labelColor=FFFFFF&color=374151" alt="TensorBlock MCP Indexed" /></a>
</p>

<p>
 <a href="README.md">English</a> ·
 <b>Tiếng Việt</b> ·
 <a href="README-zh.md">简体中文</a> ·
 <a href="README-ja.md">日本語</a> ·
 <a href="README-ko.md">한국어</a> ·
 <a href="README-es.md">Español</a>
</p>

<p>
 <a href="#tổng-quan">Tổng quan</a> ·
 <a href="#benchmark">Benchmark</a> ·
 <a href="#năng-lực-cho-ai-agent">Năng lực AI Agent</a> ·
 <a href="#bắt-đầu-nhanh">Bắt đầu nhanh</a> ·
 <a href="#mcp-server">MCP Server</a> ·
 <a href="#kiến-trúc-bảo-mật">Bảo mật</a> ·
 <a href="#phạm-vi-và-giới-hạn">Phạm vi</a> ·
 <a href="docs/whitepaper/whitepaper-vi.md"><b>Whitepaper</b></a>
</p>

</div>

---

## Tổng quan

**Rook** là trình duyệt headless cách ly OS sandbox, được xây dựng từ đầu bằng Rust kết hợp V8 cho JavaScript và WebAssembly. Rook được thiết kế cho AI Agent, tự động hoá trích xuất dữ liệu, luồng MCP và kiểm thử định sẵn: nơi các trình duyệt desktop như Chromium hay Firefox tiêu tốn quá nhiều RAM và CPU.

Thay vì bọc lại Chromium, WebKit hay Playwright, Rook tự triển khai parser HTML5, arena DOM, CSS cascade, bộ layout Flex/Grid, cây Accessibility, bộ trích xuất Markdown/Metadata và bộ render PNG/SVG/PDF 1.4 vector hoàn toàn bằng Rust, đồng thời cô lập từng trang trong một V8 isolate mới bên trong OS process sandbox.

<div align="center">
  <img src="docs/assets/terminal-demo.png" alt="Demo giao diện CLI Rook" width="100%" />
</div>

---

## Benchmark

<div align="center">
 <img src="docs/assets/benchmark-4-browsers.png" alt="So sánh Benchmark Rook vs Safari 27.3 vs Chrome 159 vs Firefox 162 vs Opera 142" width="100%" />
</div>

### Đối chiếu với 4 trình duyệt phổ biến (Apple Silicon macOS)

Đo trên 6 luồng HTTP cục bộ đồng nhất gồm CSS cascade (`cascade-3`, `cascade-1539`), truy vấn DOM (`inventory-3`, `inventory-195`) và `MutationObserver` (`observer-3`, `observer-195`). Mỗi trình duyệt chạy 288 lượt (15 lượt đo thời gian, 3 lượt đo RAM RSS, 3 lô thông lượng × 10 lượt cho từng profile), đo CPU và RSS toàn cây tiến trình. Rook luôn bật đầy đủ macOS `sandbox-exec` và V8 Heap Sandbox.

| Trình duyệt | Giao thức | Độ đúng | Trung vị p50 | Trung vị p95 | Trung vị CPU | Trung vị RAM RSS | Thông lượng |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Strict Sandbox)* | MCP Native | **288 / 288** | **5,06 ms** | **6,31 ms** | **4,92 ms** | **30,4 MiB** | **240,0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9,34 ms *(1,8×)* | 16,20 ms *(2,6×)* | 23,86 ms *(4,8×)* | 1.824,8 MiB *(60×)* | 128,1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10,62 ms *(2,1×)* | 14,06 ms *(2,2×)* | 25,38 ms *(5,2×)* | 1.090,0 MiB *(36×)* | 124,4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12,62 ms *(2,5×)* | 17,94 ms *(2,8×)* | 36,91 ms *(7,5×)* | 2.279,0 MiB *(75×)* | 91,7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22,55 ms *(4,5×)* | 37,66 ms *(6,0×)* | 50,00 ms *(10,2×)* | 307,5 MiB *(10,1×)* | 39,2 wf/s |

<details>
<summary>Chi tiết từng luồng đo (6 profile · 5 trình duyệt)</summary>

| Luồng đo | Rook p50 / RSS / wf/s | Chrome 159 p50 / RSS / wf/s | Firefox 162 p50 / RSS / wf/s | Opera 142 p50 / RSS / wf/s | Safari 27.3.1 p50 / RSS / wf/s |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `cascade-3` | **3,83 ms** · **30,1 MiB** · **313,8/s** | 12,04 ms · 1.089,5 MiB · 127,7/s | 9,31 ms · 1.812,7 MiB · 135,3/s | 11,74 ms · 2.371,2 MiB · 97,0/s | 23,36 ms · 260,2 MiB · 39,2/s |
| `cascade-1539` | **9,83 ms** · **41,3 MiB** · **103,2/s** | 18,45 ms · 1.158,1 MiB · 52,2/s | 12,77 ms · 1.866,1 MiB · 76,9/s | 25,06 ms · 2.373,5 MiB · 39,1/s | 32,13 ms · 306,6 MiB · 27,4/s |
| `inventory-3` | **3,49 ms** · **27,4 MiB** · **387,3/s** | 8,06 ms · 1.084,0 MiB · 163,9/s | 8,42 ms · 1.751,4 MiB · 166,8/s | 12,58 ms · 2.256,0 MiB · 117,2/s | 25,45 ms · 308,4 MiB · 39,9/s |
| `inventory-195` | **6,29 ms** · **32,0 MiB** · **170,3/s** | 10,51 ms · 1.105,8 MiB · 117,0/s | 8,60 ms · 1.836,9 MiB · 128,8/s | 13,03 ms · 2.281,8 MiB · 86,4/s | 19,07 ms · 318,6 MiB · 41,1/s |
| `observer-3` | **3,64 ms** · **27,8 MiB** · **309,7/s** | 10,72 ms · 1.090,6 MiB · 133,0/s | 9,37 ms · 1.879,8 MiB · 127,5/s | 11,68 ms · 2.276,1 MiB · 103,7/s | 19,11 ms · 311,0 MiB · 39,3/s |
| `observer-195` | **6,77 ms** · **30,7 MiB** · **150,0/s** | 9,46 ms · 950,0 MiB · 121,1/s | 10,60 ms · 1.753,7 MiB · 126,6/s | 12,67 ms · 1.863,6 MiB · 86,1/s | 21,74 ms · 281,4 MiB · 35,9/s |

</details>

*Ghi chú về Safari 27.3.1: Safari không có chế độ headless nên `safaridriver` điều khiển một cửa sổ WebKit hiển thị qua W3C WebDriver (đã bật Remote Automation); RAM RSS tính tổng tiến trình `Safari.app`, `safaridriver` và các tiến trình `com.apple.WebKit.*`.*

### So sánh tính năng với Playwright + Trình duyệt phổ biến

| Hạng mục | Rook 1.0.0 | Playwright + Chrome / Firefox / WebKit |
| :--- | :---: | :---: |
| Mức RAM toàn cây tiến trình | **~30 MiB** | 1.090 – 2.280 MiB |
| Lõi trình duyệt | Thuần Rust (HTML5, DOM, CSS, Flex/Grid) + V8 | C++ Blink / Gecko / WebKit |
| OS Sandbox + V8 Heap Sandbox | Tích hợp sẵn (`25/25` probe đạt) | Sandbox trình duyệt desktop |
| Lá chắn chống Prompt Injection theo Layout | Tích hợp sẵn (`6` vector văn bản ẩn) | Không có sẵn |
| Cây ARIA gắn sẵn `ref` tương tác trực tiếp | Tích hợp sẵn (`rook_inspect_a11y`) | Cần tự xây lớp snapshot |
| Trích xuất Markdown sạch & Metadata có cấu trúc | Tích hợp sẵn (`--markdown`, `--metadata`) | Cần thư viện bên ngoài |
| Xuất PDF 1.4 Vector native | Tích hợp sẵn (không cần thư viện PDF ngoài) | Chỉ có trên Chromium/PDFium |
| Warm Sandboxed CLI Daemon | Tích hợp sẵn (`5,64–6,20 ms` p50, Unix socket `0600`) | Không có |
| Profile phiên làm việc mã hoá | Tích hợp sẵn (`AES-256-GCM`, `0600` phía broker) | Thư mục profile plaintext |
| Proxy + Compat Profile + Chẩn đoán truy cập | HTTP/SOCKS5/SOCKS5H + đồng bộ `navigator` + `rook_diagnose` | Có proxy; không có phân loại lỗi sẵn |
| MCP Server `2025-11-25` tích hợp sẵn | 32 tool native, không phụ thuộc ngoài | Cần wrapper MCP riêng |

### Độ phủ kiểm chứng tự động
- **533 / 533** Rust workspace tests (`--locked --features rook-worker/v8-heap-sandbox`) · **0 cảnh báo** Clippy `-D warnings`
- **115 / 115** kiểm chứng tích hợp E2E (`scripts/check_next_level.py`) · **65 / 65** MCP `2024-11-05` tương thích ngược
- **42 / 42** kiểm thử Fetch/CORS/Abort · **25 / 25** probe OS Sandbox · **500 / 500** fuzz đa crate (0 crash) · **14 / 14** verifier nguồn ghim SHA-256

---

## Năng lực cho AI Agent

<div align="center">
 <img src="docs/assets/anti-prompt-injection.png" alt="Lá chắn chống Prompt Injection theo Layout của Rook" width="100%" />
</div>

### 1. Lọc Prompt Injection dựa trên Layout thật
Vì Rook tự tính CSS cascade và hộp layout bằng Rust, `rook_inspect_a11y` và `rook_extract_markdown` tự động lọc bỏ 6 dạng văn bản tấn công ẩn trước khi nội dung đi vào ngữ cảnh LLM: `opacity: 0`, chữ trùng màu nền, chữ siêu nhỏ (`<= 1px`), đặt ngoài màn hình (`-9999px`), cắt `0×0 overflow: hidden` và `display: none` / `visibility: hidden` / `hidden` / `inert` / `aria-hidden`.

### 2. Chính sách Transport do người dùng kiểm soát & Chẩn đoán trung thực
- **Proxy rõ ràng (`--proxy`)**: Hỗ trợ HTTP, HTTPS (`CONNECT`), SOCKS5 và SOCKS5H (phân giải DNS phía proxy `ATYP=0x03`, có user/pass), dùng lại đúng cấu hình `rustls` ghim của Rook: kết nối trực tiếp Cloudflare WARP local proxy (`socks5://127.0.0.1:40000`) hoặc proxy doanh nghiệp.
- **Hồ sơ tương thích (`--compat-profile standard`)**: Gửi bộ header trình duyệt chuẩn và đồng bộ `navigator.userAgent` / `navigator.language` trong V8 từ phía broker.
- **Cache có điều kiện & Tôn trọng Rate-Limit**: Cache `ETag`/`Last-Modified` trong RAM (`304 Not Modified`, tối đa 32 mục / 2 MiB) và tự động tôn trọng `Retry-After` khi gặp `429`/`503` (giới hạn ≤ 3 s, thử lại 1 lần).
- **Chẩn đoán trung thực (`rook_diagnose`)**: Phân loại rõ `ok`, `ua_or_header_rejected`, `rate_limited`, `auth_required`, `human_verification_required` (`cloudflare_turnstile`, `recaptcha`, `hcaptcha`, `waf_interstitial`), `geo_or_legal_blocked`, `ip_or_waf_blocked` kèm `recommended_action`: không tự ý vượt CAPTCHA hay WAF.

---

## Bắt đầu nhanh

### Chạy ngay từ bản dựng sẵn (macOS Apple Silicon)
```bash
curl -fsSL https://github.com/liongpu/rook/releases/download/v1.0.0/rook-1.0.0-macos-arm64.tar.gz | tar -xz
./rook sandbox-check && ./rook open https://example.com --markdown
```

### Biên dịch từ mã nguồn
```bash
git clone https://github.com/liongpu/rook.git
cd rook
CARGO_TARGET_DIR=target/rook-stall-strict sh scripts/build.sh --heap-sandbox
target/rook-stall-strict/release/rook sandbox-check
```

### CLI & Warm Sandboxed Daemon
```bash
# Đọc Markdown sạch (tự động lọc Prompt Injection ẩn)
rook open https://example.com --markdown

# Trích xuất Metadata có cấu trúc (JSON-LD, OpenGraph, Twitter Cards, RSS, modal)
rook open https://example.com --metadata

# Xuất PDF 1.4 vector tìm kiếm được
rook open https://example.com --pdf page.pdf

# Chạy qua proxy SOCKS5 người dùng cấu hình + hồ sơ tương thích chuẩn
rook open https://example.com \
 --proxy socks5://127.0.0.1:40000 \
 --compat-profile standard \
 --accept-language "vi-VN,vi;q=0.9,en-US;q=0.8" \
 --metadata

# Warm Sandboxed CLI Daemon (~5,6–6,2 ms/lệnh, vẫn giữ isolate V8 mới + OS sandbox đầy đủ)
rook daemon start &
rook open https://example.com --daemon --markdown
rook daemon stop
```

### Python SDK & TypeScript SDK (Không phụ thuộc ngoài)
```python
from rook_browser import RookBrowser, RookPage

with RookBrowser(
  binary="target/rook-stall-strict/release/rook",
  compat_profile="standard",
  proxy="socks5://127.0.0.1:40000",
  profile="agent-vn",
) as browser:
  page = browser.new_page("https://example.com")
  md = page.markdown()
  a11y = page.a11y(visible_only=True)
  meta = page.metadata()
  diag = page.diagnose()
  page.pdf("report.pdf")
```

```ts
import { RookBrowser } from "./sdk/typescript/rook-browser/index.mjs";

const browser = new RookBrowser({
 binary: "target/rook-stall-strict/release/rook",
 compatProfile: "standard",
 acceptLanguage: "vi-VN,vi;q=0.9,en-US;q=0.8",
});
await browser.start();
const page = await browser.newPage("https://example.com");
const { markdown } = await page.markdown();
const meta = await page.metadata();
const diag = await page.diagnose();
await browser.close();
```

---

## MCP Server

Rook tích hợp sẵn MCP server (`2025-11-25` với 32 tool, tương thích ngược `2024-11-05` với 22 tool), đi kèm **Agent Skill**, **`llms.txt`** và **System Prompt chuẩn cho LLM**.

### Cài Agent Skill & Hướng dẫn cho LLM

```bash
# Cài Agent Skill cho Claude Code, Codex, Cursor, Windsurf, Antigravity
npx skills add liongpu/rook

# Hoặc gắn trực tiếp vào thư mục skills cục bộ
ln -s /path/to/rook/skills/rook-browser ~/.agents/skills/rook-browser
```

- **Agent Skill:** [`skills/rook-browser/SKILL.md`](skills/rook-browser/SKILL.md)
- **System Prompt cho LLM:** [`prompts/rook-agent-prompt.md`](prompts/rook-agent-prompt.md) (dán thẳng vào Claude Projects, `.cursorrules` hoặc system prompt)
- **Tệp ngữ cảnh LLM:** [`llms.txt`](llms.txt)

### Câu lệnh kết nối nhanh với các công cụ AI

```bash
# Claude Code
claude mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default

# OpenAI Codex CLI
codex mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
```

**Claude Desktop / Cursor / Windsurf / Antigravity (`mcpServers` JSON):**

```json
{
 "mcpServers": {
  "rook": {
   "command": "/path/to/rook/target/rook-stall-strict/release/rook",
   "args": ["mcp", "--compat-profile", "standard", "--profile", "default"]
  }
 }
}
```

### Câu lệnh mẫu dán cho LLM bất kỳ

> Dùng các công cụ MCP của Rook (`rook_*`) để duyệt web: đọc bài bằng `rook_extract_markdown` (tự lọc chữ ẩn Prompt Injection), lấy JSON-LD/OpenGraph/RSS bằng `rook_extract_metadata`, tương tác qua `ref` tươi từ `rook_inspect_a11y(visible_only=true)`, kiểm tra lỗi chặn bằng `rook_diagnose` (báo người dùng khi gặp CAPTCHA/đăng nhập) và đóng phiên bằng `rook_session_close`.

---

## Kiến trúc bảo mật

<div align="center">
 <img src="docs/assets/architecture.png" alt="Kiến trúc hai tiến trình Broker và Sandboxed Worker của Rook" width="100%" />
</div>

- **Cách ly tiến trình**: `rook-worker` chạy trong `/usr/bin/sandbox-exec` (macOS) với nền tảng Landlock + `seccomp-bpf` cho Linux `x86_64`/`aarch64`: không quyền mạng, không đọc/ghi đĩa, không tạo tiến trình con.
- **Isolate V8 mới mỗi trang**: Giới hạn JS heap 32 MiB và Rust heap 224 MiB bên trong V8 Heap Sandbox.
- **Quyền hạn chỉ nằm ở Broker**: `rustls` TLS ghim chứng chỉ gốc Mozilla, chặn SSRF IP nội bộ, proxy, cookie và profile mã hoá AES-256-GCM (`0600`).
- **Giám sát tài nguyên 10 ms**: Giới hạn cứng 30 s CPU, 256 MiB RSS và hạn thực thi 250 ms.

---

## Phạm vi và giới hạn

- **Định hướng sử dụng**: Chuyên cho AI Agent, tự động hoá headless, trích xuất dữ liệu và MCP: không thay thế Chrome hay Safari cho WebGL/WebGPU hay phát video DRM.
- **Phạm vi benchmark**: Kết quả phản ánh các luồng HTTP cục bộ đồng nhất trên Apple Silicon macOS (tái lập bằng `scripts/`). Trình duyệt desktop còn thực hiện thêm nhiều tác vụ hiển thị toàn phần mà Rook chủ động tối giản cho luồng headless.
- **Các mốc production còn mở**: Ký mã/notarization Apple Developer ID, hạ tầng cập nhật TUF production, kiểm chứng Linux sandbox trên máy Linux thật và kiểm toán bảo mật độc lập bên thứ ba.

## Giấy phép (License)

Rook phát hành theo [Giấy phép MIT](LICENSE). Xem thêm [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) và thư mục [docs/](docs/).
