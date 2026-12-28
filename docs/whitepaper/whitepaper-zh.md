<div align="center">

# Rook 1.0.0 技术白皮书

**面向 AI Agent 的 Rust 原生操作系统沙箱无头浏览器**

<p>
  <a href="README.md">English</a> ·
  <a href="whitepaper-vi.md">Tiếng Việt</a> ·
  <b>简体中文</b> ·
  <a href="whitepaper-ja.md">日本語</a> ·
  <a href="whitepaper-ko.md">한국어</a> ·
  <a href="whitepaper-es.md">Español</a>
</p>

<p>
  <a href="../../README-zh.md">中文 README</a> ·
  <a href="https://github.com/liongpu/rook/releases/tag/v1.0.0">v1.0.0 发布包</a> ·
  <a href="https://glama.ai/mcp/servers/liongpu/rook">Glama MCP 目录</a> ·
  <a href="../../SECURITY.md">安全策略</a>
</p>

</div>

---

## 1. 摘要

Rook 是一款使用 Rust 编写并内嵌 V8 JavaScript 引擎的开源无头浏览器，专为 AI Agent、Model Context Protocol (MCP) 客户端和自动化工作流打造。与启动完整桌面浏览器的 Playwright 或 Puppeteer 封装不同，Rook 以独立的原生双进程二进制文件（`rook` 与 `rook-worker`）交付，不依赖 Chromium、WebKit 或 Node.js。

在 Apple Silicon macOS 上启用完整操作系统沙箱和 V8 Heap Sandbox 后，基于 288 次同构本地 HTTP 工作流的实测数据显示：Rook 1.0.0 的进程树中位内存占用仅为 **30.4 MiB**（比 Chrome 159 节省 36 倍，比 Firefox 162 节省 60 倍），中位 p50 延迟为 **5.06 ms**（吞吐量 **240.0 次/秒**），并内置 **32 个原生 MCP `2025-11-25` 工具**与基于真实布局的提示词注入过滤机制。

Rook 采用 **MIT / Apache-2.0** 双重开源许可，提供经过校验的 **macOS (`arm64`)**、**Linux (`x86_64`)**、**Windows (`x86_64`)** 预编译二进制包与 **Docker** 镜像配置。

---

## 2. 问题背景

使用传统桌面浏览器自动化方案将 AI Agent 接入互联网，通常会遇到四个工程瓶颈：

1. **内存与 CPU 上限：** 单个无头 Chromium 或 Firefox 进程树通常占用 1.1 GiB 至 2.3 GiB RSS 内存，并发运行十个 Agent 会话即可耗尽开发机或轻量云服务器资源。
2. **隐藏在 CSS 与 Unicode 中的间接提示词注入：** 恶意页面可通过 `opacity: 0`、`font-size: 0`、视口外负坐标、`clip-path`、`transform: scale(0)` 或不可见 Unicode Tag 字符（`U+E0000..=U+E007F`）向人类隐藏指令。仅解析原始 DOM 的抓取器会将这些隐藏文本直接送入 LLM 上下文。
3. **主机安全暴露面：** 在隔离不足的环境中访问不可信页面，可能引发针对 `localhost`、RFC1918 内网及云元数据接口（`169.254.169.254`）的 SSRF 风险、明文 Cookie 目录泄露以及 JS 引擎漏洞利用。
4. **部署链路冗长：** 传统方案往往需要组合 Node.js/Python、Playwright、数百 MB 浏览器内核、外部 MCP 封装层、Markdown 提取库与 PDF 渲染组件。

---

## 3. 双进程系统架构

Rook 通过两个独立操作系统进程严格隔离可信策略层与不可信网页执行层：

<div align="center">
  <img src="../assets/architecture.svg" alt="Rook 双进程 Broker 与沙箱 Worker 架构" width="100%" />
</div>

### 3.1. 可信 Broker 进程（`rook`）
- 承载 CLI、本地常驻守护进程（`0600` Unix 域套接字）以及原生 stdio MCP `2025-11-25` 服务。
- 执行出站网络策略、重定向校验及代理转发（HTTP CONNECT、SOCKS5、SOCKS5H）。
- 使用 **AES-256-GCM** 加密存储持久化配置文件（`0600` 权限，仅在 Broker 内解密）。
- 在启动 Worker 前关闭 `stderr` 之上的所有继承文件描述符。

### 3.2. 沙箱 Worker 进程（`rook-worker`）
- 运行纯 Rust 网页引擎：HTML5 解析器、DOM 树、CSS 级联、Flexbox/Grid 布局引擎、无障碍（ARIA）树构建器、Markdown 与结构化元数据提取器，以及零外部依赖的矢量 PDF 1.4 生成器。
- 在启用 **V8 Heap Sandbox** 的嵌入式 V8 Isolate 中执行不可信 JavaScript。
- 不具备任意文件系统访问权限、直接出站套接字权限及子进程创建权限。

### 3.3. 跨平台原生交付
- **macOS (`arm64`)：** 独立发布包（压缩约 24.1 MB），启用 Seatbelt 与 V8 Heap Sandbox。
- **Linux (`x86_64`)：** 独立发布包（压缩约 26.5 MB），仅动态链接 `libc.so.6` 和 `libm.so.6`，无需 X11、Wayland 或 GTK。
- **Windows (`x86_64`)：** 原生发布包（压缩约 24.5 MB），集成 Win32 AppContainer、Job Object 与 `BCryptGenRandom`。
- **路径重映射审计：** 构建启用 `--remap-path-prefix`，确保发布二进制中不泄露本地构建主机路径。

---

## 4. 纵深防御安全模型

Rook 默认将所有网页视为潜在对抗输入，在三大操作系统上实施分层隔离。

### 4.1. 操作系统级沙箱

| 操作系统 | Worker 隔离机制 | 主动安全探针（`rook sandbox-check`） |
| :--- | :--- | :---: |
| **macOS** | Seatbelt（`sandbox-exec`）阻断任意文件读写、直接套接字与子进程创建 + **V8 Heap Sandbox**。 | **25 / 25 通过** |
| **Linux** | **Landlock LSM**（`chdir("/")`，移除 `/proc/self` 通配符）+ **`seccomp-bpf`** 拦截 `io_uring`、`bpf`、`userfaultfd`、`perf_event_open`、`memfd_create`、`unshare`、`setns`、`process_vm_readv/writev`、`keyctl`、`kexec_*` 及套接字选项调用，直接终止 `x32` ABI 系统调用（`nr >= 0x4000_0000` -> `SECCOMP_RET_KILL_PROCESS`）+ 关闭 `fd > 2`。 | **24 / 24 通过** |
| **Windows** | 零能力 **AppContainer** + **Job Object**（`ActiveProcessLimit=1`、`KILL_ON_JOB_CLOSE`、`UILIMIT_ALL`）+ `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` + **漏洞缓解策略**（DEP、SEHOP、Heap Terminate、Bottom-Up 与 High-Entropy ASLR、Strict Handle Checks、Extension Point Disable、Image Load No Remote / No Low Label）。 | **24 / 24 通过** |

### 4.2. 网络 SSRF 与协议加固
- Worker 无法直接打开网络套接字，所有请求必须经由 Broker 审核。
- `Policy::validate_proxy_target()` 在直连、HTTP 重定向及每一跳 `--proxy` 上校验目标地址，拦截 `localhost`、回环地址（`127.0.0.0/8`、`::1`、`::ffff:127.0.0.1`）、RFC1918 私网、CGNAT、`.local`/`.internal` 域名以及云元数据地址（`169.254.169.254`）。
- HTTP CONNECT 与 HTTP/1.1 通道强制执行 RFC 9110 令牌校验并拒绝 `CR`/`LF`/`NUL` 字符，防止 CRLF 注入与请求走私。

### 4.3. 本地存储与守护进程保护
- 持久化配置文件（`--profile`）采用 **AES-256-GCM** 加密与 `0600` 权限，拒绝符号链接，并使用 `O_EXCL` 加 16 位随机十六进制临时后缀防范 TOCTOU 竞争。
- 常驻守护进程在 `bind()` 前强制父目录为仅属主可访问的 `0700` 权限，并拒绝符号链接路径。

---

## 5. 基于布局的提示词注入过滤

<div align="center">
  <img src="../assets/anti-prompt-injection.svg" alt="Rook 基于布局的提示词注入过滤流程" width="100%" />
</div>

Rook 在生成 Markdown 或 ARIA 快照之前，先在 Rust 中完成完整的 CSS 级联与 Flexbox/Grid 盒模型计算，仅保留真实可见内容，自动过滤六类隐藏文本攻击向量：

1. **可见性隐藏：** `display: none`、`visibility: hidden`、`opacity: 0`。
2. **零尺寸与裁剪隐藏：** `font-size: 0`、零宽高、`clip-path`、`clip`、`transform: scale(0)`。
3. **视口外定位：** 通过负坐标移出可视区域的元素。
4. **非渲染语义区域：** `aria-hidden="true"`、`<template>` 与 HTML 注释。
5. **前景色与背景色伪装隐藏。**
6. **不可见 Unicode 走私：** Unicode Tag 区块（`U+E0000..=U+E007F`）、双向控制覆盖字符（`U+202A..=U+202E`、`U+2066..=U+2069`）与零宽隐身字符。

---

## 6. 五款主流浏览器基准测试

<div align="center">
  <img src="../assets/benchmark-4-browsers.svg" alt="Rook 与 Firefox 162、Chrome 159、Opera 142 和 Apple Safari 27.3.1 基准对比" width="100%" />
</div>

### 6.1. 同构本地工作流测试（Apple Silicon macOS）

五款浏览器在 6 组相同的本地 HTTP 工作流上运行，涵盖 CSS 级联（`cascade-3`、`cascade-1539`）、DOM 属性查询（`inventory-3`、`inventory-195`）与 `MutationObserver`（`observer-3`、`observer-195`）。每款浏览器执行 **288 次运行**（每个场景 15 次延迟采样、3 次 RSS 内存采样、3 批 10 次吞吐测试），统计完整进程树的 CPU 与 RSS 内存。Rook 在全部测试中均开启 macOS `sandbox-exec` 与 V8 Heap Sandbox。

| 浏览器 | 协议 | 正确率 | 中位 p50 | 中位 p95 | 进程树 CPU | 进程树 RSS | 吞吐量 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(严格沙箱)* | 原生 MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8x)* | 16.20 ms *(2.6x)* | 23.86 ms *(4.8x)* | 1,824.8 MiB *(60x)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1x)* | 14.06 ms *(2.2x)* | 25.38 ms *(5.2x)* | 1,090.0 MiB *(36x)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5x)* | 17.94 ms *(2.8x)* | 36.91 ms *(7.5x)* | 2,279.0 MiB *(75x)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5x)* | 37.66 ms *(6.0x)* | 50.00 ms *(10.2x)* | 307.5 MiB *(10.1x)* | 39.2 wf/s |

> 关于 Safari 27.3.1 的说明：Safari 不提供无头模式，`safaridriver` 通过 W3C WebDriver 驱动可见 WebKit 窗口；其进程树 RSS 汇总了 `Safari.app`、`safaridriver` 以及 `com.apple.WebKit.*` 辅助进程。

### 6.2. 持续验证矩阵

| 验证项目 | 结果 |
| :--- | :--- |
| Rust 工作区 Release 测试（`--locked --features rook-worker/v8-heap-sandbox`） | **533 / 533 通过** |
| `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo fmt --check` | **0 警告** |
| 端到端集成测试套件（`scripts/check_next_level.py`） | **115 / 115 通过** |
| MCP `2024-11-05` 向后兼容套件（`scripts/check_mcp.py`） | **65 / 65 通过** |
| Fetch、CORS、Abort 与 Quota 测试套件（`scripts/check_fetch.py`） | **42 / 42 通过** |
| 多 Crate 模糊测试（DOM、CSS、Layout、A11y、Markdown、PDF） | **500 / 500（0 崩溃）** |
| Glama 托管 Docker MCP 自省验证（`protocolVersion: 2025-11-25`） | **32 / 32 工具通过** |

---

## 7. Agent 能力与快速开始

### 7.1. 32 个原生 MCP 工具（`rook mcp`）
Rook 原生实现 MCP `2025-11-25` stdio 协议，零外部依赖，涵盖五大功能域：

1. **会话与导航：** `rook_session_create`、`rook_session_close`、`rook_navigate`、`rook_open_frame`、`rook_history`、`rook_load`、`rook_set_viewport`、`rook_scroll`、`rook_wait`。
2. **ARIA 树与交互操作：** `rook_inspect_a11y`（直接返回操作引用 `e1`、`e2`...）、`rook_click`、`rook_click_at`、`rook_fill`、`rook_focus`、`rook_press_key`、`rook_type_text`、`rook_select_text`、`rook_select_option`、`rook_hover`。
3. **结构化提取：** `rook_extract_markdown`、`rook_extract_metadata`（Open Graph、JSON-LD、订阅源）、`rook_extract`、`rook_snapshot`、`rook_evaluate`。
4. **渲染与矢量 PDF：** `rook_render_png`、`rook_read_png`、`rook_render_svg`、`rook_render_pdf`（原生矢量 PDF 1.4）。
5. **网络策略与诊断：** `rook_set_request_policy`、`rook_console_logs`、`rook_network_log`、`rook_diagnose`（诊断 403/429 拦截、JS 依赖与兼容模式建议）。

除 MCP 外，Rook 还提供 **常驻沙箱 CLI 守护进程**（`5.64 - 6.20 ms` p50）、**Python** 与 **TypeScript** SDK、HTTP/SOCKS5 代理及浏览器兼容配置。

### 7.2. 快速开始

**macOS / Linux：**
```bash
curl -fsSL https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.sh | sh
rook sandbox-check
rook fetch https://example.com --markdown
```

**Windows (PowerShell)：**
```powershell
irm https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.ps1 | iex
rook sandbox-check
```

**MCP 客户端配置（Claude Desktop、Cursor、Windsurf）：**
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

## 8. 架构取舍与后续路线

Rook 专注于 AI Agent 网页浏览、洁净内容提取、表单自动化以及安全的 DOM/JavaScript 执行，不以取代完整桌面浏览器在 DRM 视频播放、复杂 WebGL/WebGPU 图形、浏览器扩展或像素级 GPU 合成测试上的场景为目标。如业务依赖完整 GPU 合成器，Playwright + Chromium 依然是更合适的工具。

**`v1.0.1` 及后续计划：**
- 为 macOS 与 Linux 提供官方 Homebrew tap。
- 新增 Linux `arm64` 预编译发布包。
- 根据真实 Agent 工作流反馈持续增强 CSS/DOM 兼容性。

**代码仓库：** https://github.com/liongpu/rook · **许可证：** MIT / Apache-2.0
