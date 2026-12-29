<div align="center">

<img src="docs/assets/rook-hero.png" alt="Rook: AI 에이전트를 위한 Rust 기반 OS 샌드박스 브라우저" width="100%" />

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
 <a href="README-zh.md">简体中文</a> ·
 <a href="README-ja.md">日本語</a> ·
 <b>한국어</b> ·
 <a href="README-es.md">Español</a>
</p>

<p>
 <a href="docs/whitepaper/whitepaper-ko.md"><b>기술 백서 (Whitepaper)</b></a>
</p>

</div>

---

## 개요

**Rook**은 AI 에이전트, 자동화 데이터 추출, MCP 워크플로우, 결정론적 테스트를 위해 Rust로 처음부터 구현하고 V8(JavaScript/WebAssembly)을 결합한 OS 샌드박스 헤드리스 브라우저입니다.

Chromium이나 Playwright 래퍼가 아닌 순수 Rust HTML5 파서, 아레나 DOM, CSS 캐스케이드, Flex/Grid 레이아웃 엔진, 접근성 트리, Markdown/메타데이터 추출기, 네이티브 PNG/SVG/벡터 PDF 1.4 렌더러를 제공하며 모든 페이지를 새 V8 Isolate와 OS 프로세스 샌드박스에 격리합니다.

---

## 벤치마크

<div align="center">
 <img src="docs/assets/benchmark-4-browsers.png" alt="Rook vs Safari 27.3 vs Chrome 159 vs Firefox 162 vs Opera 142 벤치마크" width="100%" />
</div>

### 주요 브라우저 비교 (Apple Silicon macOS)

동일한 로컬 HTTP 워크플로우 6종(CSS 캐스케이드, DOM 속성 조회, `MutationObserver`, 브라우저당 288회 실행)에서 전체 프로세스 트리 CPU와 RSS를 측정했습니다. Rook은 모든 회차에서 macOS `sandbox-exec`와 V8 Heap Sandbox를 활성화했습니다.

| 브라우저 | 프로토콜 | 정확도 | 중앙값 p50 | 중앙값 p95 | 중앙값 CPU | 중앙값 RSS | 처리량 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(엄격 샌드박스)* | 네이티브 MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8배)* | 16.20 ms *(2.6배)* | 23.86 ms *(4.8배)* | 1,824.8 MiB *(60배)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1배)* | 14.06 ms *(2.2배)* | 25.38 ms *(5.2배)* | 1,090.0 MiB *(36배)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5배)* | 17.94 ms *(2.8배)* | 36.91 ms *(7.5배)* | 2,279.0 MiB *(75배)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5배)* | 37.66 ms *(6.0배)* | 50.00 ms *(10.2배)* | 307.5 MiB *(10.1배)* | 39.2 wf/s |

*Safari 참고: Safari는 헤드리스 모드가 없어 원격 자동화를 켠 뒤 `safaridriver`로 표시되는 WebKit 창을 측정했습니다(RSS는 `Safari.app`, `safaridriver`, `com.apple.WebKit.*` 합계).*

- **지속 검증**: Rust 테스트 **533/533** · Clippy `-D warnings` **0건** · E2E 통합 **115/115** · MCP `2024-11-05` **65/65** · Fetch/CORS **42/42** · 샌드박스 프로브 **25/25** · 퍼징 **500/500** (크래시 0건).

---

## AI 에이전트 기능

<div align="center">
 <img src="docs/assets/anti-prompt-injection.png" alt="Rook 레이아웃 기반 프롬프트 인젝션 필터링" width="100%" />
</div>

- **레이아웃 기반 프롬프트 인젝션 필터링**: Rust CSS/레이아웃 단계에서 6가지 숨김 공격 텍스트(`opacity: 0`, 배경 동일 색상, `<= 1px` 초소형 폰트, 화면 밖 `-9999px`, `0×0 overflow:hidden`, `hidden`/`inert`/`aria-hidden`)를 자동 제거하고 감사 신호를 제공합니다.
- **ARIA 트리 + 직접 조작 `ref`** (`rook_inspect_a11y`), **클린 Markdown 추출** (`rook_extract_markdown`), **구조화 메타데이터** (`rook_extract_metadata`: JSON-LD, OpenGraph, Twitter Cards, RSS/Atom, 모달 감지), **네이티브 벡터 PDF 1.4 내보내기** (`rook_render_pdf`).
- **사용자 제어 전송 및 정직한 접근 진단**: `--proxy`(HTTP/HTTPS/SOCKS5/SOCKS5H, Cloudflare WARP `socks5://127.0.0.1:40000` 지원), `--compat-profile standard`(HTTP 헤더와 V8 `navigator` 동기화), `ETag/304` 캐시, `429 Retry-After` 대기, `rook_diagnose`(CAPTCHA를 우회하지 않고 정직하게 분류).
- **AES-256-GCM 암호화 프로필(`--profile`)**, **웜 샌드박스 CLI 데몬(`rook daemon`, ~5.6–6.2 ms)** 및 의존성 없는 **Python / TypeScript SDK**.

---

## 빠른 시작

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

### MCP Server · Agent Skill · LLM 프롬프트 (32개 도구)

```bash
# Agent Skill 설치 (Claude Code / Codex / Cursor / Windsurf / Antigravity)
npx skills add liongpu/rook

# Claude Code / Codex CLI 연결
claude mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
codex mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
```

- Agent Skill: [`skills/rook-browser/SKILL.md`](skills/rook-browser/SKILL.md) · LLM 프롬프트: [`prompts/rook-agent-prompt.md`](prompts/rook-agent-prompt.md) · [`llms.txt`](llms.txt)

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

## 보안 아키텍처

<div align="center">
 <img src="docs/assets/architecture.png" alt="Rook 2-프로세스 샌드박스 아키텍처" width="100%" />
</div>

- **신뢰 브로커(`rook`)**: 고정 `rustls` TLS, SSRF 차단, 프록시, 쿠키, AES-256-GCM 프로필 및 10 ms 워치독(CPU 30초 / RSS 256 MiB / 실행 제한 250 ms).
- **OS 샌드박스 워커(`rook-worker`)**: 네트워크·디스크·하위 프로세스 권한 없음; 페이지 탐색마다 새 V8 Isolate(32 MiB 상한) 생성.

[MIT 라이선스](LICENSE)로 배포됩니다. 자세한 기술 문서와 적용 범위는 [README.md](README.md)와 [docs/](docs/)를 참고하세요.
