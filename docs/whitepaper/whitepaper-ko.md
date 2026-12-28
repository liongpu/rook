<div align="center">

# Rook 1.0.0 기술 백서

**AI 에이전트를 위한 Rust 기반 OS 샌드박스 헤드리스 브라우저**

<p>
  <a href="README.md">English</a> ·
  <a href="whitepaper-vi.md">Tiếng Việt</a> ·
  <a href="whitepaper-zh.md">简体中文</a> ·
  <a href="whitepaper-ja.md">日本語</a> ·
  <b>한국어</b> ·
  <a href="whitepaper-es.md">Español</a>
</p>

<p>
  <a href="../../README-ko.md">한국어 README</a> ·
  <a href="https://github.com/liongpu/rook/releases/tag/v1.0.0">v1.0.0 릴리스</a> ·
  <a href="https://glama.ai/mcp/servers/liongpu/rook">Glama MCP 디렉터리</a> ·
  <a href="../../SECURITY.md">보안 정책</a>
</p>

</div>

---

## 1. 요약 (Executive Summary)

Rook은 AI 에이전트, Model Context Protocol (MCP) 클라이언트 및 자동화 워크플로를 위해 설계된 V8 내장 오픈소스 Rust 헤드리스 브라우저입니다. 전체 데스크톱 브라우저를 띄우는 Playwright나 Puppeteer 래퍼와 달리, Rook은 Chromium, WebKit, Node.js 의존성 없이 독립 실행되는 네이티브 바이너리 쌍(`rook` 및 `rook-worker`)으로 배포됩니다.

Apple Silicon macOS 환경에서 OS 샌드박스와 V8 Heap Sandbox를 모두 활성화한 288회 동일 로컬 HTTP 워크플로 벤치마크에서 Rook 1.0.0은 **프로세스 트리 중앙값 메모리 30.4 MiB**(Chrome 159 대비 36배 절감, Firefox 162 대비 60배 절감), **중앙값 p50 지연 5.06 ms**(처리량 **240.0 wf/s**)를 기록했으며, 레이아웃 인식 프롬프트 인젝션 필터링과 **32개 네이티브 MCP `2025-11-25` 도구**를 기본 제공합니다.

Rook은 **MIT / Apache-2.0** 이중 라이선스로 제공되며 **macOS (`arm64`)**, **Linux (`x86_64`)**, **Windows (`x86_64`)** 사전 빌드 바이너리와 **Docker** 구성을 지원합니다.

---

## 2. 해결하려는 문제

데스크톱 브라우저 자동화로 AI 에이전트를 웹에 연결할 때 네 가지 구조적 한계가 반복적으로 발생합니다.

1. **메모리 및 CPU 한계:** 헤드리스 Chromium 또는 Firefox 프로세스 트리 하나만으로도 1.1 GiB에서 2.3 GiB의 RSS 메모리를 점유합니다. 에이전트 10개를 병렬 실행하면 개발용 노트북이나 소형 VPS 자원이 빠르게 고갈됩니다.
2. **CSS와 Unicode에 숨겨진 간접 프롬프트 인젝션:** 신뢰할 수 없는 웹페이지는 `opacity: 0`, `font-size: 0`, 화면 밖 좌표, `clip-path`, `transform: scale(0)`, 또는 비가시 Unicode Tag 문자(`U+E0000..=U+E007F`)로 사람 눈에는 보이지 않는 명령을 숨길 수 있습니다. 단순 HTML 스크래퍼는 이 텍스트를 그대로 LLM 컨텍스트에 전달합니다.
3. **호스트 보안 노출:** 격리가 느슨한 래퍼로 외부 URL을 탐색하면 `localhost`, RFC1918 사설망, 클라우드 메타데이터(`169.254.169.254`)를 향한 SSRF, 평문 쿠키 디렉터리 노출 및 JS 엔진 취약점 악용 위험에 직면합니다.
4. **복잡한 배포 스택:** Node.js/Python, Playwright, 수백 MB 브라우저 바이너리, 외부 MCP 래퍼, Markdown 추출기, 별도 PDF 렌더러를 조합해야 합니다.

---

## 3. 이중 프로세스 시스템 아키텍처

Rook은 신뢰 정책 계층과 비신뢰 웹 실행 계층을 두 개의 OS 프로세스로 엄격히 분리합니다.

<div align="center">
  <img src="../assets/architecture.svg" alt="Rook 브로커 및 샌드박스 워커 이중 프로세스 아키텍처" width="100%" />
</div>

### 3.1. 신뢰 브로커 프로세스 (`rook`)
- CLI, 웜 로컬 데몬(`0600` Unix 도메인 소켓) 및 네이티브 stdio MCP `2025-11-25` 서버를 구동합니다.
- 아웃바운드 네트워크 정책, 리다이렉트 검사 및 프록시 라우팅(HTTP CONNECT, SOCKS5, SOCKS5H)을 제어합니다.
- 영구 세션 프로필을 **AES-256-GCM**(`0600`, 브로커 내부에서만 복호화)으로 암호화 관리합니다.
- 워커 생성 전 `stderr` 이상의 상속 파일 디스크립터를 모두 닫습니다.

### 3.2. 샌드박스 워커 프로세스 (`rook-worker`)
- 순수 Rust 웹 엔진(HTML5 파서, DOM, CSS 캐스케이드, Flexbox/Grid 레이아웃, ARIA 접근성 트리, Markdown/메타데이터 추출기, 외부 의존성 없는 벡터 PDF 1.4 생성기)을 실행합니다.
- 비신뢰 JavaScript를 **V8 Heap Sandbox**가 활성화된 내장 V8 Isolate에서 실행합니다.
- 임의 파일 시스템 접근 권한, 직접 네트워크 소켓 권한 및 자식 프로세스 생성 권한이 전혀 없습니다.

### 3.3. 크로스 플랫폼 네이티브 패키징
- **macOS (`arm64`):** Seatbelt 및 V8 Heap Sandbox 포함 독립 바이너리 쌍(압축 약 24.1 MB).
- **Linux (`x86_64`):** `libc.so.6`와 `libm.so.6`에만 동적 링크(압축 약 26.5 MB). X11, Wayland, GTK 불필요.
- **Windows (`x86_64`):** Win32 AppContainer, Job Object 및 `BCryptGenRandom` 기반 네이티브 바이너리 쌍(압축 약 24.5 MB).
- **빌드 경로 제거 검증:** `--remap-path-prefix`를 적용해 릴리스 바이너리에 로컬 호스트 경로가 포함되지 않도록 검증합니다.

---

## 4. 심층 방어 보안 모델

Rook은 모든 웹페이지를 적대적 입력으로 가정하고 세 OS 모두에서 계층적 격리를 적용합니다.

### 4.1. OS 수준 샌드박스

| 플랫폼 | `rook-worker` 격리 메커니즘 | 능동 보안 프로브 (`rook sandbox-check`) |
| :--- | :--- | :---: |
| **macOS** | Seatbelt(`sandbox-exec`)로 임의 파일 접근, 직접 소켓 및 하위 프로세스 차단 + **V8 Heap Sandbox**. | **25 / 25 통과** |
| **Linux** | **Landlock LSM**(`chdir("/")`, `/proc/self` 와일드카드 제거) + **`seccomp-bpf`**로 `io_uring`, `bpf`, `userfaultfd`, `perf_event_open`, `memfd_create`, `unshare`, `setns`, `process_vm_readv/writev`, `keyctl`, `kexec_*`, 소켓 옵션 호출 차단 및 `x32` ABI 시스템 콜 즉시 종료(`nr >= 0x4000_0000` -> `SECCOMP_RET_KILL_PROCESS`) + `fd > 2` 닫기. | **24 / 24 통과** |
| **Windows** | 제로 권한 **AppContainer** + **Job Object**(`ActiveProcessLimit=1`, `KILL_ON_JOB_CLOSE`, `UILIMIT_ALL`) + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` + **익스플로잇 완화 정책**(DEP, SEHOP, Heap Terminate, Bottom-Up/High-Entropy ASLR, Strict Handle Checks, Extension Point Disable, Image Load No Remote / No Low Label). | **24 / 24 통과** |

### 4.2. 네트워크 SSRF 및 프로토콜 방어
- 워커는 직접 소켓을 열 수 없으며 모든 요청은 브로커를 통과합니다.
- `Policy::validate_proxy_target()`은 직접 요청, HTTP 리다이렉트 및 모든 `--proxy` 홉에서 대상 주소를 검증하여 `localhost`, 루프백(`127.0.0.0/8`, `::1`, `::ffff:127.0.0.1`), RFC1918 사설망, CGNAT, `.local`/`.internal` 호스트 및 클라우드 메타데이터(`169.254.169.254`)를 차단합니다.
- HTTP CONNECT 터널과 HTTP/1.1 교환에서 RFC 9110 토큰 검증 및 `CR`/`LF`/`NUL` 거부를 강제해 CRLF 인젝션과 요청 스머글링을 방지합니다.

### 4.3. 로컬 스토리지 및 데몬 보호
- 영구 프로필(`--profile`)은 **AES-256-GCM**(`0600`)으로 저장하며, 심볼릭 링크 거부 및 `O_EXCL` + 무작위 16자리 16진수 임시 접미사로 TOCTOU 경쟁 상태를 차단합니다.
- 웜 데몬은 `bind()` 전 소유자 전용 `0700` 상위 디렉터리 권한을 강제하고 심볼릭 링크 대상을 거부합니다.

---

## 5. 레이아웃 인식 프롬프트 인젝션 필터링

<div align="center">
  <img src="../assets/anti-prompt-injection.svg" alt="Rook 레이아웃 인식 프롬프트 인젝션 필터링 파이프라인" width="100%" />
</div>

Rook은 Markdown이나 ARIA 스냅샷을 생성하기 전에 Rust에서 실제 CSS 캐스케이드와 Flexbox/Grid 박스 지오메트리를 계산하여 사용자에게 실제로 보이는 텍스트만 추출합니다. 여섯 가지 숨김 텍스트 공격 벡터를 자동 제거합니다.

1. **가시성 억제:** `display: none`, `visibility: hidden`, `opacity: 0`.
2. **제로 크기 및 클리핑:** `font-size: 0`, 너비/높이 0, `clip-path`, `clip`, `transform: scale(0)`.
3. **화면 밖 배치:** 음수 좌표로 뷰포트 밖에 밀어낸 요소.
4. **비렌더링 시맨틱 영역:** `aria-hidden="true"`, `<template>`, HTML 주석.
5. **배경색과 동일한 저대비 위장 텍스트.**
6. **비가시 Unicode 스머글링:** Unicode Tag 블록(`U+E0000..=U+E007F`), Bidi 제어 문자(`U+202A..=U+202E`, `U+2066..=U+2069`), 제로 너비 스텔스 문자.

---

## 6. 검증된 5대 브라우저 벤치마크

<div align="center">
  <img src="../assets/benchmark-4-browsers.svg" alt="Rook vs Firefox 162, Chrome 159, Opera 142, Apple Safari 27.3.1 벤치마크" width="100%" />
</div>

### 6.1. 동일 로컬 HTTP 워크플로 측정 (Apple Silicon macOS)

CSS 캐스케이드(`cascade-3`, `cascade-1539`), DOM 속성 쿼리(`inventory-3`, `inventory-195`), `MutationObserver`(`observer-3`, `observer-195`) 6개 워크플로에서 5개 브라우저를 비교했습니다. 각 브라우저는 **288회 실행**(프로필당 지연 15회, RSS 3회, 10회 처리량 배치 3회)을 수행했으며 전체 프로세스 트리의 CPU와 RSS를 합산했습니다. Rook은 모든 실행에서 macOS `sandbox-exec`와 V8 Heap Sandbox를 활성화했습니다.

| 브라우저 | 프로토콜 | 정확도 | 중앙값 p50 | 중앙값 p95 | 트리 CPU | 트리 RSS | 처리량 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Strict Sandbox)* | Native MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8x)* | 16.20 ms *(2.6x)* | 23.86 ms *(4.8x)* | 1,824.8 MiB *(60x)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1x)* | 14.06 ms *(2.2x)* | 25.38 ms *(5.2x)* | 1,090.0 MiB *(36x)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5x)* | 17.94 ms *(2.8x)* | 36.91 ms *(7.5x)* | 2,279.0 MiB *(75x)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5x)* | 37.66 ms *(6.0x)* | 50.00 ms *(10.2x)* | 307.5 MiB *(10.1x)* | 39.2 wf/s |

> Safari 27.3.1 참고 사항: Safari는 헤드리스 모드를 제공하지 않으므로 `safaridriver`가 W3C WebDriver를 통해 표시되는 WebKit 창을 구동합니다. 트리 RSS는 `Safari.app`, `safaridriver` 및 `com.apple.WebKit.*` 헬퍼 프로세스의 합계입니다.

### 6.2. 지속적 검증 매트릭스

| 검증 항목 | 결과 |
| :--- | :--- |
| Rust 워크스페이스 릴리스 테스트 (`--locked --features rook-worker/v8-heap-sandbox`) | **533 / 533 통과** |
| `cargo clippy --workspace --all-targets -- -D warnings` & `cargo fmt --check` | **경고 0건** |
| E2E 통합 테스트 (`scripts/check_next_level.py`) | **115 / 115 통과** |
| MCP `2024-11-05` 하위 호환 테스트 (`scripts/check_mcp.py`) | **65 / 65 통과** |
| Fetch, CORS, Abort, Quota 테스트 (`scripts/check_fetch.py`) | **42 / 42 통과** |
| 멀티 크레이트 퍼징 (DOM, CSS, Layout, A11y, Markdown, PDF) | **500 / 500 (크래시 0)** |
| Glama 호스팅 Docker MCP 검증 (`protocolVersion: 2025-11-25`) | **32 / 32 도구 검증 완료** |

---

## 7. 에이전트 기능 및 빠른 시작

### 7.1. 32개 네이티브 MCP 도구 (`rook mcp`)
외부 의존성 없이 MCP `2025-11-25` stdio 규격을 네이티브 구현합니다.

1. **세션 및 탐색:** `rook_session_create`, `rook_session_close`, `rook_navigate`, `rook_open_frame`, `rook_history`, `rook_load`, `rook_set_viewport`, `rook_scroll`, `rook_wait`.
2. **ARIA 및 상호작용:** `rook_inspect_a11y`(직접 액션 ref `e1`, `e2`... 제공), `rook_click`, `rook_click_at`, `rook_fill`, `rook_focus`, `rook_press_key`, `rook_type_text`, `rook_select_text`, `rook_select_option`, `rook_hover`.
3. **구조화 추출:** `rook_extract_markdown`, `rook_extract_metadata`(Open Graph, JSON-LD, 피드), `rook_extract`, `rook_snapshot`, `rook_evaluate`.
4. **렌더링 및 벡터 PDF:** `rook_render_png`, `rook_read_png`, `rook_render_svg`, `rook_render_pdf`(네이티브 벡터 PDF 1.4).
5. **네트워크 정책 및 진단:** `rook_set_request_policy`, `rook_console_logs`, `rook_network_log`, `rook_diagnose`(403/429 차단 원인, JS 필요 여부 및 호환성 가이드 분류).

MCP 외에도 **웜 샌드박스 CLI 데몬**(`5.64 - 6.20 ms` p50), **Python** 및 **TypeScript** SDK, HTTP/SOCKS5 프록시, 호환 프로필을 제공합니다.

### 7.2. 빠른 시작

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

**MCP 클라이언트 설정 (Claude Desktop, Cursor, Windsurf):**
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

## 8. 아키텍처 트레이드오프 및 로드맵

Rook은 AI 에이전트 브라우징, 정제된 콘텐츠 추출, 폼 자동화 및 안전한 DOM/JavaScript 실행에 집중합니다. DRM 동영상 재생, 복잡한 WebGL/WebGPU 그래픽, 브라우저 확장 프로그램 또는 Chromium 컴포지터 기반 픽셀 단위 시각 회귀 테스트를 대체하는 것이 목표는 아닙니다. 완전한 GPU 컴포지터가 필요한 경우 Playwright + Chromium이 적합합니다.

**`v1.0.1` 이후 계획:**
- macOS 및 Linux용 공식 Homebrew tap 제공.
- Linux `arm64` 사전 빌드 바이너리 추가.
- 실제 에이전트 워크플로 피드백 기반 CSS/DOM 호환성 지속 확대.

**저장소:** https://github.com/liongpu/rook · **라이선스:** MIT / Apache-2.0
