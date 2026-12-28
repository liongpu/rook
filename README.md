<div align="center">

<img src="docs/assets/rook-hero.svg" alt="Rook: Rust-native sandboxed browser for AI agents" width="100%" />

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
 <b>English</b> ·
 <a href="README-vi.md">Tiếng Việt</a> ·
 <a href="README-zh.md">简体中文</a> ·
 <a href="README-ja.md">日本語</a> ·
 <a href="README-ko.md">한국어</a> ·
 <a href="README-es.md">Español</a>
</p>

<p>
 <a href="#overview">Overview</a> ·
 <a href="#benchmarks">Benchmarks</a> ·
 <a href="#agent-capabilities">Agent Capabilities</a> ·
 <a href="#quick-start">Quick Start</a> ·
 <a href="#mcp-server">MCP &amp; LLM Setup</a> ·
 <a href="#security-architecture">Security</a> ·
 <a href="#scope-and-limitations">Scope</a> ·
 <a href="docs/whitepaper/README.md"><b>Whitepaper</b></a>
</p>

</div>

---

## Overview

**Rook** is a headless, OS-sandboxed browser engine built from scratch in Rust with V8 for JavaScript and WebAssembly. It is designed specifically for AI agents, automated extraction, MCP workflows, and deterministic testing where full Chromium/Firefox instances consume excessive memory and CPU.

Instead of wrapping Chromium, WebKit, or Playwright, Rook implements its own HTML5 parser, arena DOM, CSS cascade, Flex/Grid layout engine, accessibility tree, Markdown/metadata extractors, and native PNG/SVG/PDF 1.4 renderers directly in Rust, while isolating every page inside a fresh V8 isolate and an OS process sandbox.

<div align="center">
  <img src="docs/assets/terminal-demo.svg" alt="Rook CLI Terminal Demo" width="100%" />
</div>

---

## Benchmarks

<div align="center">
 <img src="docs/assets/benchmark-4-browsers.svg" alt="Rook vs Safari 27.3 vs Chrome 159 vs Firefox 162 vs Opera 142 Benchmark" width="100%" />
</div>

### Mainstream Browser Comparison (Apple Silicon macOS)

Measured across 6 matched local HTTP workflows covering CSS cascade (`cascade-3`, `cascade-1539`), DOM attribute/inventory queries (`inventory-3`, `inventory-195`), and `MutationObserver` (`observer-3`, `observer-195`). Each browser runs 288 workflows (15 timing trials, 3 RSS memory trials, and 3 throughput batches of 10 per profile) with full process-tree CPU and RSS accounting. Rook runs with macOS `sandbox-exec` and V8 Heap Sandbox active on every trial.

| Browser | Protocol | Correctness | Median p50 | Median p95 | Median Tree CPU | Median Tree RSS | Throughput |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Strict Sandbox)* | Native MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8×)* | 16.20 ms *(2.6×)* | 23.86 ms *(4.8×)* | 1,824.8 MiB *(60×)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1×)* | 14.06 ms *(2.2×)* | 25.38 ms *(5.2×)* | 1,090.0 MiB *(36×)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5×)* | 17.94 ms *(2.8×)* | 36.91 ms *(7.5×)* | 2,279.0 MiB *(75×)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5×)* | 37.66 ms *(6.0×)* | 50.00 ms *(10.2×)* | 307.5 MiB *(10.1×)* | 39.2 wf/s |

<details>
<summary>Per-workflow breakdown across all 6 profiles (5 browsers)</summary>

| Workflow | Rook p50 / RSS / wf/s | Chrome 159 p50 / RSS / wf/s | Firefox 162 p50 / RSS / wf/s | Opera 142 p50 / RSS / wf/s | Safari 27.3.1 p50 / RSS / wf/s |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `cascade-3` | **3.83 ms** · **30.1 MiB** · **313.8/s** | 12.04 ms · 1,089.5 MiB · 127.7/s | 9.31 ms · 1,812.7 MiB · 135.3/s | 11.74 ms · 2,371.2 MiB · 97.0/s | 23.36 ms · 260.2 MiB · 39.2/s |
| `cascade-1539` | **9.83 ms** · **41.3 MiB** · **103.2/s** | 18.45 ms · 1,158.1 MiB · 52.2/s | 12.77 ms · 1,866.1 MiB · 76.9/s | 25.06 ms · 2,373.5 MiB · 39.1/s | 32.13 ms · 306.6 MiB · 27.4/s |
| `inventory-3` | **3.49 ms** · **27.4 MiB** · **387.3/s** | 8.06 ms · 1,084.0 MiB · 163.9/s | 8.42 ms · 1,751.4 MiB · 166.8/s | 12.58 ms · 2,256.0 MiB · 117.2/s | 25.45 ms · 308.4 MiB · 39.9/s |
| `inventory-195` | **6.29 ms** · **32.0 MiB** · **170.3/s** | 10.51 ms · 1,105.8 MiB · 117.0/s | 8.60 ms · 1,836.9 MiB · 128.8/s | 13.03 ms · 2,281.8 MiB · 86.4/s | 19.07 ms · 318.6 MiB · 41.1/s |
| `observer-3` | **3.64 ms** · **27.8 MiB** · **309.7/s** | 10.72 ms · 1,090.6 MiB · 133.0/s | 9.37 ms · 1,879.8 MiB · 127.5/s | 11.68 ms · 2,276.1 MiB · 103.7/s | 19.11 ms · 311.0 MiB · 39.3/s |
| `observer-195` | **6.77 ms** · **30.7 MiB** · **150.0/s** | 9.46 ms · 950.0 MiB · 121.1/s | 10.60 ms · 1,753.7 MiB · 126.6/s | 12.67 ms · 1,863.6 MiB · 86.1/s | 21.74 ms · 281.4 MiB · 35.9/s |

</details>

*Note on Safari 27.3.1: Safari has no headless mode, so `safaridriver` drives a visible WebKit window over W3C WebDriver (with Remote Automation enabled); its process-tree RSS sums `Safari.app`, `safaridriver`, and `com.apple.WebKit.*` helpers.*

### Feature Comparison vs. Playwright + Mainstream Browsers

| Feature | Rook 1.0.0 | Playwright + Chrome / Firefox / WebKit |
| :--- | :---: | :---: |
| Typical Process-Tree Memory | **~30 MiB** | 1,090 – 2,280 MiB |
| Core Engine | Pure Rust (HTML5, DOM, CSS, Flex/Grid) + V8 | C++ Blink / Gecko / WebKit |
| OS Sandbox + V8 Heap Sandbox | Built-in (`25/25` active probes) | Full desktop browser sandbox |
| Layout-Aware Prompt-Injection Shield | Built-in (`6` hidden-text vectors) | Not included |
| ARIA Tree with Direct Action Refs | Built-in (`rook_inspect_a11y`) | Requires custom snapshot layer |
| Clean Markdown & Structured Metadata | Built-in (`--markdown`, `--metadata`) | Requires external libraries |
| Native Vector PDF 1.4 Export | Built-in (zero PDF dependencies) | Chromium/PDFium only |
| Warm Sandboxed CLI Daemon | Built-in (`5.64–6.20 ms` p50, Unix socket `0600`) | Not included |
| Encrypted Persistent Profiles | Built-in (`AES-256-GCM`, `0600` broker-only) | Plaintext browser profile directory |
| Explicit Proxy + Compat Profile + Diagnostics | HTTP/SOCKS5/SOCKS5H + synced `navigator` + `rook_diagnose` | Proxy supported; no built-in triage |
| Native MCP `2025-11-25` Server | Built-in (`32` tools, zero dependencies) | Requires external MCP wrapper |

### Continuous Verification

| Test Suite | Result |
| :--- | :--- |
| Rust workspace release tests (`--locked --features rook-worker/v8-heap-sandbox`) | **533 / 533 passing** |
| `cargo clippy --workspace --all-targets -- -D warnings` & `cargo fmt --check` | **0 warnings** |
| Offline pinned upstream source & patch verifiers | **14 / 14 passing** |
| End-to-end integration suite (`scripts/check_next_level.py`: 32 MCP tools, A11y, Markdown, Metadata, PDF, HTTP/SOCKS5 proxy, compat profile, ETag/304, 429 retry, diagnostics, encrypted profiles, daemon, Python & TS SDKs) | **115 / 115 passing** |
| Legacy MCP `2024-11-05` compatibility (`scripts/check_mcp.py`, 22 tools) | **65 / 65 passing** |
| Fetch / CORS / Abort / Quota suite (`scripts/check_fetch.py`) | **42 / 42 passing** |
| Active OS sandbox & V8 heap sandbox probes (`rook sandbox-check`) | **25 / 25 passing** |
| Multi-crate adversarial fuzzing (DOM, CSS, Layout, A11y, Markdown, PDF) | **500 / 500 (0 crashes)** |

---

## Agent Capabilities

<div align="center">
 <img src="docs/assets/anti-prompt-injection.svg" alt="Rook Layout-Aware Prompt-Injection Shield" width="100%" />
</div>

### 1. Layout-Aware Prompt-Injection Filtering
Because Rook evaluates real CSS styles and layout boxes in Rust, both `rook_inspect_a11y` and `rook_extract_markdown` automatically filter out hidden text vectors before content reaches an LLM:
- `opacity: 0` (`zero_opacity`)
- Foreground color matching background color (`color_matches_background`)
- Micro-font text `<= 1px` (`micro_font_size`)
- Offscreen-positioned elements such as `left: -9999px` (`offscreen_positioned`)
- Zero-dimension `overflow: hidden` clips (`clipped_zero_box`)
- `display: none`, `visibility: hidden`, `hidden`, `inert`, and `aria-hidden`

Every filtered node is counted and reported via structured `hidden_text_signals` for auditing.

### 2. User-Controlled Transport Policy & Honest Diagnostics
- **Explicit Proxy Support (`--proxy`)**: Native HTTP, HTTPS (`CONNECT`), SOCKS5, and SOCKS5H (remote DNS `ATYP=0x03`, optional username/password) reusing Rook's pinned `rustls` TLS configuration. Works directly with local SOCKS5 proxies such as Cloudflare WARP (`socks5://127.0.0.1:40000`) or corporate HTTP proxies.
- **Compatibility Profile (`--compat-profile standard`)**: Sends standard browser navigation headers (`User-Agent`, `Accept`, `Accept-Language`, `Sec-Fetch-*`, `Upgrade-Insecure-Requests`) and synchronizes `navigator.userAgent` and `navigator.language` inside V8 from the trusted broker.
- **Polite Caching & Rate-Limit Handling**: Bounded in-memory `ETag` / `Last-Modified` cache (`304 Not Modified`, max 32 entries / 2 MiB) plus bounded automatic `Retry-After` handling on HTTP `429`/`503` (capped at 3 s, 1 retry).
- **Honest Access Diagnostics (`rook_diagnose`)**: Every navigation classifies outcomes (`ok`, `ua_or_header_rejected`, `rate_limited`, `auth_required`, `human_verification_required`, `geo_or_legal_blocked`, `ip_or_waf_blocked`, `network_blocked_or_timeout`) and identifies challenge providers (`cloudflare_turnstile`, `recaptcha`, `hcaptcha`, `waf_interstitial`) with a clear `recommended_action`. Rook never attempts to bypass CAPTCHAs or anti-bot gates.

### 3. Modern Web APIs & Encrypted Persistent Profiles
- Precompiled V8 startup snapshot with `fetch` (CORS/preflight/abort), `EventSource` (SSE), `ResizeObserver`, `MutationObserver`, `IntersectionObserver`, `Blob`, `File`, `ReadableStream`, `TextEncoder`/`TextDecoder`, `atob`/`btoa`, `crypto.randomUUID`/`getRandomValues` (`aws-lc-rs`), and `URL`/`URLSearchParams`.
- Broker-managed persistent profiles (`--profile <name>`) encrypt cookies (including `HttpOnly`) and `localStorage` with **AES-256-GCM** using atomic `0600` file writes. Workers have zero disk access.

---

## Quick Start

### Install Prebuilt Binary (macOS Apple Silicon)
```bash
curl -fsSL https://github.com/liongpu/rook/releases/download/v1.0.0/rook-1.0.0-macos-arm64.tar.gz | tar -xz
./rook sandbox-check && ./rook open https://example.com --markdown
```

### One-Line Install (macOS, Linux, Windows, Docker)

```bash
# macOS (Apple Silicon) & Linux (x86_64) - downloads, verifies SHA-256, and runs sandbox-check
curl -fsSL https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.sh | sh
```

```powershell
# Windows (x86_64 PowerShell) - downloads, verifies SHA-256, and runs sandbox-check
irm https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.ps1 | iex
```

```bash
# Docker (stdio MCP server or headless CLI on any container host)
docker build -t rook:1.0.0 https://github.com/liongpu/rook.git
docker run --rm -i rook:1.0.0 mcp --compat-profile standard
```

### Prebuilt Release Archives

Download the verified binary pair (`rook` + `rook-worker`) directly from [GitHub Releases](https://github.com/liongpu/rook/releases/tag/v1.0.0) and verify against `SHA256SUMS.txt`:

| Platform | Archive | Native OS Sandbox | Verified Probes |
| :--- | :--- | :--- | :---: |
| **macOS Apple Silicon (`arm64`)** | `rook-1.0.0-macos-arm64.tar.gz` | Apple Seatbelt (`sandbox-exec`) + V8 Heap Sandbox | 25 / 25 |
| **Linux (`x86_64`)** | `rook-1.0.0-linux-x86_64.tar.gz` | Landlock LSM + hardened `seccomp-bpf` + `/proc` guard | 24 / 24 |
| **Windows (`x86_64`)** | `rook-1.0.0-windows-x86_64.zip` | Zero-capability AppContainer + Job Object + Exploit Mitigations | 24 / 24 |

### Build from Source
Requires Rust (`1.99+`) and Python 3 (optional on Windows with `ROOK_SKIP_PYTHON_VERIFY=1`). Supports macOS (`arm64`), Linux (`x86_64`), and Windows (`x86_64`).

```bash
git clone https://github.com/liongpu/rook.git
cd rook
# macOS (with V8 Heap Sandbox):
CARGO_TARGET_DIR=target/rook-stall-strict sh scripts/build.sh --heap-sandbox

# Linux x86_64:
sh scripts/build.sh

# Verify all active OS sandbox probes
./target/release/rook sandbox-check
```

### CLI & Warm Sandboxed Daemon
```bash
# Clean Markdown (automatically strips hidden prompt injections)
rook open https://example.com --markdown

# Structured metadata (JSON-LD, OpenGraph, Twitter Cards, canonical, RSS/Atom, modal detection)
rook open https://example.com --metadata

# Searchable native vector PDF 1.4
rook open https://example.com --pdf page.pdf

# Route through a user-configured SOCKS5 proxy + standard compatibility headers
rook open https://example.com \
 --proxy socks5://127.0.0.1:40000 \
 --compat-profile standard \
 --accept-language "en-US,en;q=0.9" \
 --metadata

# Warm Sandboxed CLI Daemon (~5.6–6.2 ms p50 per call, fresh V8 isolate + full OS sandbox)
rook daemon start &
rook open https://example.com --daemon --markdown
rook daemon stop
```

### Python SDK (Zero Dependencies)
```python
from rook_browser import RookBrowser, RookPage

with RookBrowser(
  binary="target/rook-stall-strict/release/rook",
  compat_profile="standard",
  proxy="socks5://127.0.0.1:40000", # Optional user-configured proxy
  profile="research-agent",     # Optional AES-256-GCM encrypted profile
) as browser:
  page = browser.new_page("https://example.com")

  md = page.markdown()
  a11y = page.a11y(visible_only=True)
  btn = RookPage.find_ref(a11y, role="button", name="Submit")
  page.hover(btn)
  page.click(btn)

  meta = page.metadata()
  diag = page.diagnose()
  page.pdf("report.pdf")
```

### TypeScript / ESM SDK (Zero Dependencies)
```ts
import { RookBrowser } from "./sdk/typescript/rook-browser/index.mjs";

const browser = new RookBrowser({
 binary: "target/rook-stall-strict/release/rook",
 compatProfile: "standard",
 acceptLanguage: "en-US,en;q=0.9",
});

await browser.start();
const page = await browser.newPage("https://example.com");
const { markdown, stripped_hidden_nodes } = await page.markdown();
const meta = await page.metadata();
const diag = await page.diagnose();
await page.pdf("snapshot.pdf");
await browser.close();
```

---

## MCP Server

Rook ships with a built-in stdio MCP server supporting both **`2025-11-25` (32 tools)** and legacy **`2024-11-05` (22 tools)**, plus an installable Agent Skill, `llms.txt`, and ready-to-paste LLM prompt instructions.

### Install Agent Skill & LLM Instructions

```bash
# Install the Rook Agent Skill (Claude Code, Codex, Cursor, Windsurf, Antigravity)
npx skills add liongpu/rook

# Or copy/symlink locally into your agent skills directory
ln -s /path/to/rook/skills/rook-browser ~/.agents/skills/rook-browser
```

- **Agent Skill**: [`skills/rook-browser/SKILL.md`](skills/rook-browser/SKILL.md)
- **LLM System Prompt**: [`prompts/rook-agent-prompt.md`](prompts/rook-agent-prompt.md) (copy into Claude Projects, `.cursorrules`, or custom agent prompts)
- **LLM Context Manifest**: [`llms.txt`](llms.txt)

### Connect to Coding Agents & Clients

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

### Copy-Paste Prompt for Any LLM

> Use the Rook MCP tools (`rook_*`) to browse: read pages with `rook_extract_markdown` (auto-filters hidden prompt injections), extract schemas with `rook_extract_metadata`, interact via live refs from `rook_inspect_a11y(visible_only=true)`, diagnose blocks with `rook_diagnose` (escalate CAPTCHAs/login to the user), and close sessions with `rook_session_close`.

<details>
<summary>Complete 32-tool MCP reference</summary>

| Group | Tools |
| :--- | :--- |
| **Session & Navigation** | `rook_session_create`, `rook_session_close`, `rook_navigate`, `rook_load`, `rook_history`, `rook_open_frame`, `rook_set_viewport` |
| **Perception & Diagnostics** | `rook_snapshot`, `rook_inspect_a11y`, `rook_extract_markdown`, `rook_extract_metadata`, `rook_extract`, `rook_diagnose` |
| **Interaction** | `rook_click`, `rook_click_at`, `rook_hover`, `rook_fill`, `rook_select_option`, `rook_focus`, `rook_type_text`, `rook_select_text`, `rook_press_key`, `rook_scroll` |
| **Execution & Waiting** | `rook_evaluate` *(supports `await_promise`)*, `rook_wait` *(`selector`, `text`, `text_gone`, `network_idle`)* |
| **Rendering & Export** | `rook_render_png`, `rook_read_png`, `rook_render_svg`, `rook_render_pdf` |
| **DevTools & Policy** | `rook_console_logs`, `rook_network_log`, `rook_set_request_policy` |

</details>

---

## Security Architecture

<div align="center">
 <img src="docs/assets/architecture.svg" alt="Rook Two-Process Sandboxed Architecture" width="100%" />
</div>

- **Process Isolation**: `rook-worker` runs inside native kernel isolation on every supported OS: macOS `/usr/bin/sandbox-exec` (25/25 probes), Linux Landlock LSM + `seccomp-bpf` (24/24 probes + `resource-check`), and Windows zero-capability AppContainer + Job Object (24/24 probes). In all modes, direct network access, arbitrary filesystem reads/writes, and child process execution are denied by the OS kernel.
- **Fresh Isolate per Navigation**: Every page load constructs a clean V8 isolate (32 MiB JS heap cap) and Rust DOM host (with V8 Heap Sandbox enabled on macOS arm64 builds).
- **Broker-Only Authority**: Pinned `rustls` TLS with Mozilla roots, private-IP SSRF blocking, proxy routing, cookies, and AES-256-GCM profiles stay strictly inside the trusted broker.
- **Resource Watchdog**: A native 10 ms sampler (`proc_pid_rusage` on macOS, `/proc` on Linux, Win32 `GetProcessTimes`/`K32GetProcessMemoryInfo` on Windows) enforces 30 s cumulative CPU, 256 MiB worker RSS, 224 MiB Rust heap allocator ceiling, and a 250 ms execution deadline.

---

## Scope and Limitations

- **Target Workload**: Built for AI agents, headless automation, structured extraction, and MCP integrations. It is not a full desktop replacement for Chrome or Safari on WebGL/WebGPU, DRM video, or complex multimedia apps.
- **Benchmark Scope**: Numbers reflect matched local HTTP workflows on Apple Silicon macOS (reproducible via `scripts/`). Mainstream browsers perform additional default desktop work (full compositing, site isolation, history) that Rook intentionally omits for headless agent workloads.
- **Open Production Milestones**: Apple Developer ID code signing/notarization, Windows Authenticode signing, live production TUF update hosting, and independent third-party security audits remain open.
- **No Bot-Check Evasion**: Rook classifies CAPTCHA and WAF interstitials honestly (`human_verification_required`) for human escalation rather than attempting evasion.

---

## Workspace Crates

| Crate / Package | Responsibility |
| :--- | :--- |
| `crates/rook-cli` | Trusted broker, CLI, MCP server, Warm Daemon, AES-256-GCM Profiles, Resource Watchdog |
| `crates/rook-worker` | OS-sandboxed worker executable, bounded Rust allocator, macOS/Linux sandbox policies |
| `crates/rook-runtime` | V8 isolate lifecycle, precompiled startup snapshot, Web APIs |
| `crates/rook-dom` | Arena HTML5 parser/DOM, Shadow DOM, Forms, Selectors, Markdown & Metadata extractors |
| `crates/rook-css` | CSS tokenizer, cascade, custom properties, `@media`, `@import`, `calc()` |
| `crates/rook-layout` | Block/inline/flex/grid layout, ARIA + Prompt-Injection tree, PNG/SVG/PDF 1.4 renderers |
| `crates/rook-net` | Pinned `rustls` transport, SSRF guard, HTTP/SOCKS5 proxy, ETag cache, 429 retry, Diagnostics |
| `crates/rook-protocol` | Bounded NDJSON IPC schema & chunked streaming (`<= 512 KiB`) |
| `crates/rook-font` · `rook-image` · `rook-channel` · `rook-launch` · `rook-process` | Native glyph shaping, raster decode, kqueue wait channel, isolated spawn & CPU/RSS telemetry |
| `sdk/python/rook_browser` · `sdk/typescript/rook-browser` | Zero-dependency Python and TypeScript/ESM SDKs |

## License

Rook is released under the [MIT License](LICENSE). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [docs/](docs/) for third-party component notices and technical specifications.
