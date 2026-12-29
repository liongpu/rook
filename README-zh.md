<div align="center">

<img src="docs/assets/rook-hero.png" alt="Rook: 面向 AI Agent 的 Rust 原生沙箱浏览器" width="100%" />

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
 <a href="README-vi.md">Tiếng Việt</a> ·
 <b>简体中文</b> ·
 <a href="README-ja.md">日本語</a> ·
 <a href="README-ko.md">한국어</a> ·
 <a href="README-es.md">Español</a>
</p>

<p>
 <a href="docs/whitepaper/whitepaper-zh.md"><b>技术白皮书 (Whitepaper)</b></a>
</p>

</div>

---

## 概述

**Rook** 是一款从零使用 Rust 编写、搭载 V8（JavaScript/WebAssembly）的 OS 级沙箱无头浏览器，专为 AI Agent、自动化数据提取、MCP 工作流与确定性测试而设计。

与封装 Chromium 或 Playwright 不同，Rook 用纯 Rust 实现了 HTML5 解析器、Arena DOM、CSS 级联、Flex/Grid 布局引擎、无障碍树、Markdown/元数据提取器与原生 PNG/SVG/矢量 PDF 1.4 渲染器，并在每次页面加载时启动全新 V8 Isolate 与操作系统进程沙箱。

---

## 基准测试

<div align="center">
 <img src="docs/assets/benchmark-4-browsers.png" alt="Rook vs Safari 27.3 vs Chrome 159 vs Firefox 162 vs Opera 142 基准对比" width="100%" />
</div>

### 主流浏览器对比（Apple Silicon macOS）

在 6 个相同的本地 HTTP 工作流（CSS 级联、DOM 属性查询与 `MutationObserver`，每个浏览器共 288 轮）中统计完整进程树 CPU 与 RSS 内存；Rook 全程启用 macOS `sandbox-exec` 与 V8 Heap Sandbox：

| 浏览器 | 协议 | 正确率 | 中位 p50 | 中位 p95 | 中位进程树 CPU | 中位进程树 RSS | 串行吞吐量 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(严格沙箱)* | 原生 MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8×)* | 16.20 ms *(2.6×)* | 23.86 ms *(4.8×)* | 1,824.8 MiB *(60×)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1×)* | 14.06 ms *(2.2×)* | 25.38 ms *(5.2×)* | 1,090.0 MiB *(36×)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5×)* | 17.94 ms *(2.8×)* | 36.91 ms *(7.5×)* | 2,279.0 MiB *(75×)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5×)* | 37.66 ms *(6.0×)* | 50.00 ms *(10.2×)* | 307.5 MiB *(10.1×)* | 39.2 wf/s |

*Safari 说明：Safari 无无头模式，因此 `safaridriver` 在开启远程自动化后驱动可见 WebKit 窗口，RSS 统计涵盖 `Safari.app`、`safaridriver` 及 `com.apple.WebKit.*` 进程。*

- **持续验证**：**533/533** Rust 工作区测试 · **0** Clippy 告警 · **115/115** 端到端集成测试 · **65/65** MCP `2024-11-05` 兼容测试 · **42/42** Fetch/CORS 测试 · **25/25** 沙箱探针 · **500/500** 模糊测试（0 崩溃）。

---

## Agent 核心能力

<div align="center">
 <img src="docs/assets/anti-prompt-injection.png" alt="Rook 布局感知提示词注入过滤" width="100%" />
</div>

- **布局感知防提示词注入**：在 Rust CSS 与布局计算阶段自动过滤 6 类隐藏攻击文本（`opacity: 0`、与背景同色、超小字号 `<= 1px`、屏外偏移 `-9999px`、`0×0 overflow:hidden`、`hidden`/`inert`/`aria-hidden`），并输出结构化审计信号。
- **ARIA 无障碍树 + 直接交互 `ref`**（`rook_inspect_a11y`）、**纯净 Markdown 提取**（`rook_extract_markdown`）、**结构化元数据**（`rook_extract_metadata`：JSON-LD、OpenGraph、Twitter Cards、RSS/Atom、Modal 弹窗检测）以及**原生矢量 PDF 1.4 导出**（`rook_render_pdf`）。
- **用户可控传输与诚实诊断**：支持 `--proxy`（HTTP/HTTPS/SOCKS5/SOCKS5H，可直接接入 Cloudflare WARP `socks5://127.0.0.1:40000`）、`--compat-profile standard`（同步 HTTP 请求头与 V8 `navigator`）、`ETag/304` 缓存、`429 Retry-After` 退避及 `rook_diagnose`（精准识别 Turnstile/reCAPTCHA/hCaptcha/401/451/UA 拒绝，不绕过验证码）。
- **AES-256-GCM 加密持久化会话（`--profile`）**、**预热沙箱 CLI 守护进程（`rook daemon`，~5.6–6.2 ms/次）**以及零依赖 **Python / TypeScript SDK**。

---

## 快速开始

```bash
git clone https://github.com/liongpu/rook.git
cd rook
CARGO_TARGET_DIR=target/rook-stall-strict sh scripts/build.sh --heap-sandbox
target/rook-stall-strict/release/rook sandbox-check

rook open https://example.com --markdown
rook open https://example.com --metadata
rook open https://example.com --pdf page.pdf
rook open https://example.com --proxy socks5://127.0.0.1:40000 --compat-profile standard --metadata

rook daemon start &
rook open https://example.com --daemon --markdown
```

### MCP Server、Agent Skill 与 LLM 指令（32 工具）

```bash
# 安装 Agent Skill（支持 Claude Code / Codex / Cursor / Windsurf / Antigravity）
npx skills add liongpu/rook

# 接入 Claude Code / Codex CLI
claude mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
codex mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
```

- Agent Skill: [`skills/rook-browser/SKILL.md`](skills/rook-browser/SKILL.md) · LLM 提示词: [`prompts/rook-agent-prompt.md`](prompts/rook-agent-prompt.md) · [`llms.txt`](llms.txt)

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

---

## 安全架构

<div align="center">
 <img src="docs/assets/architecture.png" alt="Rook 双进程沙箱安全架构" width="100%" />
</div>

- **受信任 Broker（`rook`）** 独占固定 `rustls` TLS、SSRF 防护、代理、Cookie、AES-256-GCM 加密 Profile 与 10 ms 资源看门狗（30 s CPU / 256 MiB RSS / 250 ms 执行期限）。
- **OS 沙箱 Worker（`rook-worker`）** 无网络、无磁盘、无子进程权限；每次导航创建全新 V8 Isolate（32 MiB 堆上限）。

本项目采用 [MIT 许可证](LICENSE)。完整技术说明与适用范围请参考 [README.md](README.md) 与 [docs/](docs/)。
