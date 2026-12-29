<div align="center">

<img src="docs/assets/rook-hero.png" alt="Rook: Navegador Rust con sandbox de SO para agentes de IA" width="100%" />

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
 <a href="README-ko.md">한국어</a> ·
 <b>Español</b>
</p>

<p>
 <a href="docs/whitepaper/whitepaper-es.md"><b>Whitepaper Técnico</b></a>
</p>

</div>

---

## Descripción general

**Rook** es un navegador headless con sandbox de sistema operativo escrito desde cero en Rust junto con V8 para JavaScript y WebAssembly. Está diseñado para agentes de IA, extracción automatizada, flujos MCP y pruebas deterministas donde los navegadores de escritorio consumen demasiada RAM y CPU.

En lugar de envolver Chromium o Playwright, Rook implementa en Rust puro su propio parser HTML5, DOM en arena, cascada CSS, motor de layout Flex/Grid, árbol de accesibilidad, extractores de Markdown/metadatos y renderizadores nativos PNG/SVG/PDF 1.4 vectorial, aislando cada página en un V8 Isolate nuevo dentro de un sandbox de SO.

---

## Benchmarks

<div align="center">
 <img src="docs/assets/benchmark-4-browsers.png" alt="Benchmark Rook vs Safari 27.3 vs Chrome 159 vs Firefox 162 vs Opera 142" width="100%" />
</div>

### Comparativa frente a navegadores convencionales (Apple Silicon macOS)

Medido en 6 flujos HTTP locales idénticos (cascada CSS, consultas DOM y `MutationObserver`, 288 ejecuciones por navegador) con contabilidad completa de CPU y RSS del árbol de procesos. Rook ejecuta macOS `sandbox-exec` y V8 Heap Sandbox en cada corrida.

| Navegador | Protocolo | Exactitud | Mediana p50 | Mediana p95 | Mediana CPU | Mediana RSS | Rendimiento |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Sandbox estricto)* | MCP nativo | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8×)* | 16.20 ms *(2.6×)* | 23.86 ms *(4.8×)* | 1,824.8 MiB *(60×)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1×)* | 14.06 ms *(2.2×)* | 25.38 ms *(5.2×)* | 1,090.0 MiB *(36×)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5×)* | 17.94 ms *(2.8×)* | 36.91 ms *(7.5×)* | 2,279.0 MiB *(75×)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5×)* | 37.66 ms *(6.0×)* | 50.00 ms *(10.2×)* | 307.5 MiB *(10.1×)* | 39.2 wf/s |

*Nota sobre Safari 27.3.1: Safari no dispone de modo headless, por lo que `safaridriver` controla una ventana visible de WebKit vía W3C WebDriver (con Remote Automation habilitado); el RSS suma `Safari.app`, `safaridriver` y los procesos `com.apple.WebKit.*`.*

- **Verificación continua**: **533/533** pruebas Rust · **0** advertencias Clippy · **115/115** pruebas E2E · **65/65** compatibilidad MCP `2024-11-05` · **42/42** Fetch/CORS · **25/25** sondas sandbox · **500/500** pruebas fuzz (0 fallos).

---

## Capacidades para agentes

<div align="center">
 <img src="docs/assets/anti-prompt-injection.png" alt="Escudo anti-Prompt-Injection consciente del layout en Rook" width="100%" />
</div>

- **Filtrado anti-Prompt-Injection consciente del layout**: Elimina automáticamente 6 vectores de texto oculto (`opacity: 0`, mismo color que el fondo, micro-fuente `<= 1px`, fuera de pantalla `-9999px`, `0×0 overflow:hidden`, `hidden`/`inert`/`aria-hidden`) durante el cálculo de layout en Rust.
- **Árbol ARIA con `ref` accionables** (`rook_inspect_a11y`), **Markdown limpio** (`rook_extract_markdown`), **metadatos estructurados** (`rook_extract_metadata`: JSON-LD, OpenGraph, Twitter Cards, RSS/Atom, detección de modales) y **exportación PDF 1.4 vectorial** (`rook_render_pdf`).
- **Transporte controlado por el usuario y diagnóstico honesto**: `--proxy` (HTTP/HTTPS/SOCKS5/SOCKS5H, compatible con Cloudflare WARP `socks5://127.0.0.1:40000`), `--compat-profile standard` (sincroniza cabeceras HTTP y `navigator`), caché `ETag/304`, reintento `429 Retry-After` y `rook_diagnose` (sin evasión de CAPTCHAs).
- **Perfiles cifrados AES-256-GCM (`--profile`)**, **daemon CLI precalentado (`rook daemon`, ~5.6–6.2 ms)** y **SDKs sin dependencias en Python y TypeScript/ESM**.

---

## Inicio rápido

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

### MCP Server, Agent Skill e instrucciones para LLMs (32 herramientas)

```bash
# Instalar Agent Skill (Claude Code / Codex / Cursor / Windsurf / Antigravity)
npx skills add liongpu/rook

# Conectar con Claude Code / Codex CLI
claude mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
codex mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
```

- Agent Skill: [`skills/rook-browser/SKILL.md`](skills/rook-browser/SKILL.md) · Prompt LLM: [`prompts/rook-agent-prompt.md`](prompts/rook-agent-prompt.md) · [`llms.txt`](llms.txt)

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

## Arquitectura de seguridad

<div align="center">
 <img src="docs/assets/architecture.png" alt="Arquitectura de dos procesos con sandbox de Rook" width="100%" />
</div>

- **Broker de confianza (`rook`)**: gestiona `rustls` TLS fijado, bloqueo SSRF, proxy, cookies, perfiles AES-256-GCM y watchdog de 10 ms (30 s CPU / 256 MiB RSS / límite 250 ms).
- **Worker en sandbox (`rook-worker`)**: sin red, sin sistema de archivos y sin subprocesos; cada navegación crea un V8 Isolate limpio (límite 32 MiB).

Distribuido bajo [Licencia MIT](LICENSE). Consulta [README.md](README.md) y [docs/](docs/) para especificaciones completas y alcance.
