<div align="center">

# Rook 1.0.0 Technical Whitepaper

**An OS-Sandboxed Rust Headless Browser Built for AI Agents**

<p>
  <b>English</b> ·
  <a href="whitepaper-vi.md">Tiếng Việt</a> ·
  <a href="whitepaper-zh.md">简体中文</a> ·
  <a href="whitepaper-ja.md">日本語</a> ·
  <a href="whitepaper-ko.md">한국어</a> ·
  <a href="whitepaper-es.md">Español</a>
</p>

<p>
  <a href="../../README.md">Repository README</a> ·
  <a href="https://github.com/liongpu/rook/releases/tag/v1.0.0">v1.0.0 Releases</a> ·
  <a href="https://glama.ai/mcp/servers/liongpu/rook">Glama MCP Listing</a> ·
  <a href="../../SECURITY.md">Security Policy</a>
</p>

</div>

---

## 1. Executive Summary

Rook is an open-source headless web browser written in Rust with an embedded V8 JavaScript engine, built specifically for AI agents, Model Context Protocol (MCP) clients, and automated workflows. Unlike Playwright or Puppeteer wrappers that launch full desktop browsers, Rook ships as a standalone native binary pair (`rook` and `rook-worker`) with no Chromium, WebKit, or Node.js dependency.

Measured across 288 matched local HTTP workflows on Apple Silicon macOS with full OS sandboxing and V8 Heap Sandbox enabled, Rook 1.0.0 uses **30.4 MiB median process-tree RAM** (36x leaner than Chrome 159 and 60x leaner than Firefox 162), completes workflows in **5.06 ms median p50** (240.0 workflows/sec), and exposes **32 native MCP `2025-11-25` tools** with built-in layout-aware prompt-injection filtering.

Rook is dual-licensed under **MIT / Apache-2.0** and ships verified prebuilt binaries for **macOS (`arm64`)**, **Linux (`x86_64`)**, **Windows (`x86_64`)**, and **Docker**.

---

## 2. Problem Statement

Wiring AI agents to the open web using desktop browser automation creates four recurring engineering bottlenecks:

1. **Memory and CPU ceiling:** A single headless Chromium or Firefox process tree routinely consumes 1.1 GiB to 2.3 GiB of RSS memory. Running ten parallel agent sessions exhausts a developer workstation or modest cloud VM.
2. **Indirect prompt injection hidden in CSS and Unicode:** Untrusted pages can hide instructions from human viewers using `opacity: 0`, `font-size: 0`, off-screen coordinates, `clip-path`, `transform: scale(0)`, or invisible Unicode Tag characters (`U+E0000..=U+E007F`). Raw HTML scrapers and DOM-only converters pass these hidden instructions directly into the model context window.
3. **Host security exposure:** Browsing untrusted URLs inside loosely isolated wrappers exposes local environments to SSRF against `localhost`, private RFC1918 networks, and cloud metadata endpoints (`169.254.169.254`), plaintext browser cookie directories, and JavaScript engine exploits.
4. **Operational complexity:** Deploying agent browsing typically requires assembling Node.js or Python, Playwright, hundreds of megabytes of browser binaries, an external MCP wrapper, a Readability/Markdown pipeline, and a separate PDF renderer.

---

## 3. Two-Process System Architecture

Rook enforces a strict privilege boundary by separating trusted policy enforcement from untrusted web content execution across two OS processes:

<div align="center">
  <img src="../assets/architecture.svg" alt="Rook two-process broker and sandboxed worker architecture" width="100%" />
</div>

### 3.1. Trusted Broker Process (`rook`)
- Hosts the CLI, warm local daemon (Unix domain socket `0600`), and native stdio MCP `2025-11-25` server.
- Enforces outbound network policy, redirect checks, and proxy routing (HTTP CONNECT, SOCKS5, SOCKS5H).
- Manages persistent session profiles encrypted at rest with **AES-256-GCM** (`0600`, decrypted exclusively inside the broker).
- Closes inherited file descriptors above `stderr` before spawning workers.

### 3.2. Sandboxed Worker Process (`rook-worker`)
- Executes the pure-Rust web engine: HTML5 parser, DOM tree, CSS cascade, Flexbox/Grid layout engine, accessibility (ARIA) tree builder, clean Markdown and structured metadata extractor, and zero-dependency vector PDF 1.4 generator.
- Runs untrusted JavaScript inside an embedded **V8 isolate** with **V8 Heap Sandbox** enabled.
- Holds zero ambient filesystem permissions, zero direct outbound socket privileges, and zero child-process spawning rights.

### 3.3. Cross-Platform Native Packaging
- **macOS (`arm64`):** Self-contained release pair (~24.1 MB compressed) with Seatbelt and V8 Heap Sandbox.
- **Linux (`x86_64`):** Self-contained release pair (~26.5 MB compressed) dynamically linking only `libc.so.6` and `libm.so.6`, with no X11, Wayland, or GTK runtime dependencies.
- **Windows (`x86_64`):** Native release pair (~24.5 MB compressed) using Win32 AppContainer, Job Objects, and `BCryptGenRandom`.
- **Reproducible path hygiene:** Release builds remap build paths (`--remap-path-prefix`) and verify zero local host paths inside compiled binaries.

---

## 4. Defense-in-Depth Security Model

Rook assumes web pages are adversarial and applies layered isolation modeled on browser sandbox hardening lessons across macOS, Linux, and Windows.

### 4.1. Operating System Sandboxes

| Platform | Worker Containment Mechanisms | Active Probe Suite (`rook sandbox-check`) |
| :--- | :--- | :---: |
| **macOS** | Seatbelt (`sandbox-exec`) blocking arbitrary filesystem access, raw sockets, and subprocess execution + **V8 Heap Sandbox**. | **25 / 25 passing** |
| **Linux** | **Landlock LSM** (`chdir("/")`, no `/proc/self` wildcard) + **`seccomp-bpf`** blocking `io_uring`, `bpf`, `userfaultfd`, `perf_event_open`, `memfd_create`, `unshare`, `setns`, `process_vm_readv/writev`, `keyctl`, `kexec_*`, socket option calls, and killing `x32` ABI syscalls (`nr >= 0x4000_0000` -> `SECCOMP_RET_KILL_PROCESS`) + `/proc/self/fd` closure above `fd 2`. | **24 / 24 passing** |
| **Windows** | Zero-capability **AppContainer** + **Job Object** (`ActiveProcessLimit=1`, `KILL_ON_JOB_CLOSE`, `UILIMIT_ALL`) + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` + **Exploit Mitigation Policy** (DEP, SEHOP, Heap Terminate, Bottom-Up and High-Entropy ASLR, Strict Handle Checks, Extension Point Disable, Image Load No Remote / No Low Label). | **24 / 24 passing** |

### 4.2. Network SSRF and Protocol Hardening
- Workers cannot open network sockets directly; every fetch goes through the broker.
- `Policy::validate_proxy_target()` validates destinations across direct fetches, HTTP redirects, and every `--proxy` hop, blocking `localhost`, loopback (`127.0.0.0/8`, `::1`, `::ffff:127.0.0.1`), RFC1918 private ranges, CGNAT, `.local`/`.internal` hostnames, and cloud metadata (`169.254.169.254`).
- HTTP CONNECT tunnels and HTTP/1.1 exchanges enforce RFC 9110 token validation and reject `CR`/`LF`/`NUL` characters to stop CRLF injection and request smuggling.

### 4.3. Local Storage and Daemon Hardening
- Persistent profiles (`--profile`) are encrypted with **AES-256-GCM** using `0600` files, refusing symlinks and using `O_EXCL` with random 16-hex temp suffixes to prevent TOCTOU races.
- The warm daemon enforces owner-only `0700` parent directory permissions before `bind()` and refuses symlink targets.

---

## 5. Layout-Aware Prompt-Injection Filtering

<div align="center">
  <img src="../assets/anti-prompt-injection.svg" alt="Rook layout-aware prompt-injection filtering pipeline" width="100%" />
</div>

Because Rook computes real CSS cascade and Flexbox/Grid box geometry in Rust before generating Markdown or ARIA snapshots, it evaluates visual visibility rather than blindly dumping DOM text. Extraction filters six common hidden-text prompt-injection vectors:

1. **Visibility suppression:** `display: none`, `visibility: hidden`, `opacity: 0`.
2. **Zero-size and clipped geometry:** `font-size: 0`, zero width/height, `clip-path`, `clip`, `transform: scale(0)`.
3. **Off-screen positioning:** Negative coordinates pushed outside the rendered viewport.
4. **Non-rendered semantic regions:** `aria-hidden="true"`, `<template>`, HTML comments.
5. **Low-contrast / matching foreground-background camouflage.**
6. **Invisible Unicode smuggling:** Unicode Tag block (`U+E0000..=U+E007F`), Bidi overrides (`U+202A..=U+202E`, `U+2066..=U+2069`), and zero-width stealth characters.

---

## 6. Verified Benchmarks (5 Browsers)

<div align="center">
  <img src="../assets/benchmark-4-browsers.svg" alt="Rook vs Firefox 162, Chrome 159, Opera 142, and Apple Safari 27.3.1 benchmarks" width="100%" />
</div>

### 6.1. Matched Local Workflow Suite (Apple Silicon macOS)

All five browsers were benchmarked across 6 identical local HTTP workflows covering CSS cascade (`cascade-3`, `cascade-1539`), DOM inventory queries (`inventory-3`, `inventory-195`), and `MutationObserver` (`observer-3`, `observer-195`). Each browser completed **288 runs** (15 timing trials, 3 RSS memory trials, and 3 throughput batches of 10 per workflow), with full process-tree CPU and RSS accounting. Rook ran with macOS `sandbox-exec` and V8 Heap Sandbox enabled on every run.

| Browser | Protocol | Correctness | Median p50 | Median p95 | Median Tree CPU | Median Tree RSS | Throughput |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Strict Sandbox)* | Native MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8x)* | 16.20 ms *(2.6x)* | 23.86 ms *(4.8x)* | 1,824.8 MiB *(60x)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1x)* | 14.06 ms *(2.2x)* | 25.38 ms *(5.2x)* | 1,090.0 MiB *(36x)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5x)* | 17.94 ms *(2.8x)* | 36.91 ms *(7.5x)* | 2,279.0 MiB *(75x)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5x)* | 37.66 ms *(6.0x)* | 50.00 ms *(10.2x)* | 307.5 MiB *(10.1x)* | 39.2 wf/s |

> Note on Safari 27.3.1: Safari has no headless mode, so `safaridriver` drives a visible WebKit window over W3C WebDriver; its process-tree RSS totals `Safari.app`, `safaridriver`, and `com.apple.WebKit.*` helpers.

### 6.2. Continuous Verification Matrix

| Verification Layer | Status |
| :--- | :--- |
| Rust workspace release tests (`--locked --features rook-worker/v8-heap-sandbox`) | **533 / 533 passing** |
| `cargo clippy --workspace --all-targets -- -D warnings` & `cargo fmt --check` | **0 warnings** |
| End-to-end integration suite (`scripts/check_next_level.py`) | **115 / 115 passing** |
| Legacy MCP `2024-11-05` compatibility (`scripts/check_mcp.py`) | **65 / 65 passing** |
| Fetch, CORS, Abort, and Quota suite (`scripts/check_fetch.py`) | **42 / 42 passing** |
| Multi-crate adversarial fuzzing (DOM, CSS, Layout, A11y, Markdown, PDF) | **500 / 500 (0 crashes)** |
| Hosted Glama Docker MCP introspection (`protocolVersion: 2025-11-25`) | **32 / 32 tools verified** |

---

## 7. Agent Capabilities and Quick Start

### 7.1. 32 Native MCP Tools (`rook mcp`)
Rook implements the MCP `2025-11-25` stdio specification natively with zero external dependencies across five operational groups:

1. **Session & Navigation:** `rook_session_create`, `rook_session_close`, `rook_navigate`, `rook_open_frame`, `rook_history`, `rook_load`, `rook_set_viewport`, `rook_scroll`, `rook_wait`.
2. **ARIA & Interactive Actions:** `rook_inspect_a11y` (returns direct refs `e1`, `e2`, ...), `rook_click`, `rook_click_at`, `rook_fill`, `rook_focus`, `rook_press_key`, `rook_type_text`, `rook_select_text`, `rook_select_option`, `rook_hover`.
3. **Structured Extraction:** `rook_extract_markdown`, `rook_extract_metadata` (Open Graph, JSON-LD, feeds), `rook_extract`, `rook_snapshot`, `rook_evaluate`.
4. **Rendering & Vector PDF:** `rook_render_png`, `rook_read_png`, `rook_render_svg`, `rook_render_pdf` (native vector PDF 1.4).
5. **Network Policy & Triage:** `rook_set_request_policy`, `rook_console_logs`, `rook_network_log`, `rook_diagnose` (classifies 403/429 blocks, missing JS, and compatibility hints).

Outside MCP, Rook provides a **Warm Sandboxed CLI Daemon** (`5.64 - 6.20 ms` p50), **Python** and **TypeScript** SDKs, explicit HTTP/SOCKS5 proxy support, and compatibility profiles.

### 7.2. Quick Start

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

**MCP Client Configuration (Claude Desktop, Cursor, Windsurf):**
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

## 8. Trade-offs and Roadmap

Rook is intentionally scoped for AI agent browsing, structured content extraction, form automation, and secure DOM/JavaScript execution. It does not aim to replace full desktop browsers for DRM video playback, complex WebGL/WebGPU graphics, browser extensions, or pixel-exact visual regression testing against Chromium's compositor. When a workflow requires a full GPU compositor, Playwright + Chromium remains the right tool.

**Planned for `v1.0.1` and beyond:**
- Official Homebrew tap for macOS and Linux (`brew install`).
- Prebuilt Linux `arm64` release artifacts.
- Continued CSS/DOM compatibility expansion driven by real-world agent feedback.

**Repository:** https://github.com/liongpu/rook · **License:** MIT / Apache-2.0
