<div align="center">

# Whitepaper Técnico de Rook 1.0.0

**Navegador Headless en Rust con Sandbox de Sistema Operativo para Agentes de IA**

<p>
  <a href="README.md">English</a> ·
  <a href="whitepaper-vi.md">Tiếng Việt</a> ·
  <a href="whitepaper-zh.md">简体中文</a> ·
  <a href="whitepaper-ja.md">日本語</a> ·
  <a href="whitepaper-ko.md">한국어</a> ·
  <b>Español</b>
</p>

<p>
  <a href="../../README-es.md">README en Español</a> ·
  <a href="https://github.com/liongpu/rook/releases/tag/v1.0.0">Lanzamiento v1.0.0</a> ·
  <a href="https://glama.ai/mcp/servers/liongpu/rook">Directorio Glama MCP</a> ·
  <a href="../../SECURITY.md">Política de Seguridad</a>
</p>

</div>

---

## 1. Resumen Ejecutivo

Rook es un navegador web headless de código abierto escrito en Rust con motor JavaScript V8 integrado, diseñado específicamente para agentes de IA, clientes de Model Context Protocol (MCP) y flujos automatizados. A diferencia de envoltorios como Playwright o Puppeteer que lanzan navegadores de escritorio completos, Rook se distribuye como un par de binarios nativos independientes (`rook` y `rook-worker`), sin dependencias de Chromium, WebKit ni Node.js.

En 288 flujos HTTP locales equivalentes sobre Apple Silicon macOS con sandbox de sistema operativo y V8 Heap Sandbox activos, Rook 1.0.0 consume **30.4 MiB de memoria RAM mediana del árbol de procesos** (36x menos que Chrome 159 y 60x menos que Firefox 162), logra una latencia mediana **p50 de 5.06 ms** (**240.0 flujos/seg**) y expone **32 herramientas MCP `2025-11-25` nativas** con filtrado de inyección de prompts basado en el diseño visual real.

Rook cuenta con licencia dual **MIT / Apache-2.0** y binarios precompilados verificados para **macOS (`arm64`)**, **Linux (`x86_64`)**, **Windows (`x86_64`)** y **Docker**.

---

## 2. Planteamiento del Problema

Conectar agentes de IA a la web mediante automatización de navegadores de escritorio introduce cuatro cuellos de botella recurrentes:

1. **Techo de memoria y CPU:** Un solo árbol de procesos headless de Chromium o Firefox consume habitualmente entre 1.1 GiB y 2.3 GiB de memoria RSS. Ejecutar diez agentes en paralelo agota rápidamente una estación de trabajo o un VPS pequeño.
2. **Inyección indirecta de prompts oculta en CSS y Unicode:** Páginas no confiables pueden ocultar instrucciones mediante `opacity: 0`, `font-size: 0`, coordenadas fuera de pantalla, `clip-path`, `transform: scale(0)` o caracteres invisibles Unicode Tag (`U+E0000..=U+E007F`). Los scrapers basados solo en HTML entregan ese texto oculto directamente al contexto del LLM.
3. **Exposición de seguridad del host:** Navegar URLs no confiables sin aislamiento estricto abre riesgos de SSRF hacia `localhost`, redes privadas RFC1918 y metadatos cloud (`169.254.169.254`), directorios de cookies en texto plano y explotación del motor JS.
4. **Complejidad operativa:** Integrar navegación para agentes suele requerir ensamblar Node.js o Python, Playwright, cientos de megabytes de binarios, un servidor MCP externo, librerías de conversión a Markdown y un generador de PDF aparte.

---

## 3. Arquitectura de Dos Procesos

Rook aplica un límite de privilegios estricto separando la gestión de políticas confiables de la ejecución de contenido web no confiable en dos procesos del sistema operativo:

<div align="center">
  <img src="../assets/architecture.svg" alt="Arquitectura de dos procesos broker y worker en sandbox de Rook" width="100%" />
</div>

### 3.1. Proceso Broker Confiable (`rook`)
- Ejecuta la CLI, el demonio local persistente (socket Unix `0600`) y el servidor nativo stdio MCP `2025-11-25`.
- Aplica la política de red saliente, validación de redirecciones y enrutamiento de proxy (HTTP CONNECT, SOCKS5, SOCKS5H).
- Gestiona perfiles de sesión persistentes cifrados en reposo con **AES-256-GCM** (archivos `0600`, descifrados únicamente dentro del broker).
- Cierra todos los descriptores de archivo heredados por encima de `stderr` antes de iniciar cada worker.

### 3.2. Proceso Worker Aislado (`rook-worker`)
- Ejecuta el motor web en Rust puro: analizador HTML5, árbol DOM, cascada CSS, motor de diseño Flexbox/Grid, árbol de accesibilidad ARIA, extractor limpio de Markdown y metadatos, y generador vectorial PDF 1.4 sin dependencias externas.
- Ejecuta JavaScript no confiable dentro de un **V8 isolate** integrado con **V8 Heap Sandbox** activo.
- Carece de permisos arbitrarios de sistema de archivos, sockets de red directos o creación de subprocesos.

### 3.3. Empaquetado Nativo Multiplataforma
- **macOS (`arm64`):** Par de binarios autónomos (~24.1 MB comprimidos) con Seatbelt y V8 Heap Sandbox.
- **Linux (`x86_64`):** Par de binarios autónomos (~26.5 MB comprimidos) enlazados dinámicamente solo con `libc.so.6` y `libm.so.6`, sin X11, Wayland ni GTK.
- **Windows (`x86_64`):** Par nativo (~24.5 MB comprimidos) con Win32 AppContainer, Job Objects y `BCryptGenRandom`.
- **Higiene de rutas en compilación:** Las compilaciones aplican `--remap-path-prefix` y verifican cero rutas locales dentro de los binarios publicados.

---

## 4. Modelo de Seguridad en Profundidad

Rook trata cada página web como entrada potencialmente maliciosa y aplica aislamiento por capas en los tres sistemas operativos.

### 4.1. Sandboxes de Sistema Operativo

| Plataforma | Mecanismos de Aislamiento de `rook-worker` | Pruebas Activas (`rook sandbox-check`) |
| :--- | :--- | :---: |
| **macOS** | Seatbelt (`sandbox-exec`) bloqueando acceso arbitrario a archivos, sockets directos y subprocesos + **V8 Heap Sandbox**. | **25 / 25 aprobadas** |
| **Linux** | **Landlock LSM** (`chdir("/")`, sin comodín `/proc/self`) + **`seccomp-bpf`** bloqueando `io_uring`, `bpf`, `userfaultfd`, `perf_event_open`, `memfd_create`, `unshare`, `setns`, `process_vm_readv/writev`, `keyctl`, `kexec_*`, llamadas de opciones de socket y terminando syscalls `x32` ABI (`nr >= 0x4000_0000` -> `SECCOMP_RET_KILL_PROCESS`) + cierre de `/proc/self/fd` > 2. | **24 / 24 aprobadas** |
| **Windows** | **AppContainer** sin capacidades + **Job Object** (`ActiveProcessLimit=1`, `KILL_ON_JOB_CLOSE`, `UILIMIT_ALL`) + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` + **Exploit Mitigation Policy** (DEP, SEHOP, Heap Terminate, Bottom-Up y High-Entropy ASLR, Strict Handle Checks, Extension Point Disable, Image Load No Remote / No Low Label). | **24 / 24 aprobadas** |

### 4.2. Protección contra SSRF y Endurecimiento de Protocolo
- Los workers no pueden abrir sockets de red directamente; cada solicitud pasa por el broker.
- `Policy::validate_proxy_target()` valida destinos en peticiones directas, redirecciones HTTP y cada salto `--proxy`, bloqueando `localhost`, loopback (`127.0.0.0/8`, `::1`, `::ffff:127.0.0.1`), rangos privados RFC1918, CGNAT, dominios `.local`/`.internal` y metadatos cloud (`169.254.169.254`).
- Los túneles HTTP CONNECT e intercambios HTTP/1.1 validan tokens según RFC 9110 y rechazan caracteres `CR`/`LF`/`NUL` para prevenir inyección CRLF y contrabando de peticiones.

### 4.3. Protección de Almacenamiento Local y Demonio
- Los perfiles persistentes (`--profile`) se cifran con **AES-256-GCM** en archivos `0600`, rechazan enlaces simbólicos y emplean `O_EXCL` con sufijos aleatorios de 16 caracteres hexadecimales para evitar condiciones de carrera TOCTOU.
- El demonio local exige permisos `0700` exclusivos del propietario en el directorio padre antes de `bind()` y rechaza destinos symlink.

---

## 5. Filtrado de Inyección de Prompts Basado en Diseño

<div align="center">
  <img src="../assets/anti-prompt-injection.svg" alt="Canal de filtrado de inyección de prompts basado en diseño de Rook" width="100%" />
</div>

Al calcular la cascada CSS y la geometría real de cajas Flexbox/Grid en Rust antes de generar Markdown o árboles ARIA, Rook evalúa la visibilidad real del contenido en lugar de volcar el DOM sin filtrar. Se eliminan seis vectores habituales de texto oculto:

1. **Supresión de visibilidad:** `display: none`, `visibility: hidden`, `opacity: 0`.
2. **Tamaño cero y recorte geométrico:** `font-size: 0`, ancho/alto cero, `clip-path`, `clip`, `transform: scale(0)`.
3. **Posicionamiento fuera de pantalla:** Coordenadas negativas fuera del viewport.
4. **Regiones semánticas no renderizadas:** `aria-hidden="true"`, `<template>`, comentarios HTML.
5. **Camuflaje por bajo contraste entre texto y fondo.**
6. **Contrabando Unicode invisible:** Bloque Unicode Tag (`U+E0000..=U+E007F`), controles Bidi (`U+202A..=U+202E`, `U+2066..=U+2069`) y caracteres de ancho cero.

---

## 6. Benchmarks Verificados (5 Navegadores)

<div align="center">
  <img src="../assets/benchmark-4-browsers.svg" alt="Benchmarks de Rook frente a Firefox 162, Chrome 159, Opera 142 y Apple Safari 27.3.1" width="100%" />
</div>

### 6.1. Conjunto de Flujos HTTP Locales Equivalentes (Apple Silicon macOS)

Los cinco navegadores se midieron en 6 flujos HTTP locales idénticos cubriendo cascada CSS (`cascade-3`, `cascade-1539`), consultas DOM (`inventory-3`, `inventory-195`) y `MutationObserver` (`observer-3`, `observer-195`). Cada navegador ejecutó **288 pruebas** (15 de latencia, 3 de memoria RSS y 3 lotes de 10 para rendimiento por flujo), contabilizando CPU y RSS del árbol completo de procesos. Rook ejecutó macOS `sandbox-exec` y V8 Heap Sandbox en el 100% de las pruebas.

| Navegador | Protocolo | Exactitud | Mediana p50 | Mediana p95 | CPU del Árbol | RSS del Árbol | Rendimiento |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Sandbox Estricto)* | MCP Nativo | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8x)* | 16.20 ms *(2.6x)* | 23.86 ms *(4.8x)* | 1,824.8 MiB *(60x)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1x)* | 14.06 ms *(2.2x)* | 25.38 ms *(5.2x)* | 1,090.0 MiB *(36x)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5x)* | 17.94 ms *(2.8x)* | 36.91 ms *(7.5x)* | 2,279.0 MiB *(75x)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5x)* | 37.66 ms *(6.0x)* | 50.00 ms *(10.2x)* | 307.5 MiB *(10.1x)* | 39.2 wf/s |

> Nota sobre Safari 27.3.1: Safari no dispone de modo headless, por lo que `safaridriver` controla una ventana visible de WebKit mediante W3C WebDriver; su RSS suma `Safari.app`, `safaridriver` y los procesos auxiliares `com.apple.WebKit.*`.

### 6.2. Matriz de Verificación Continua

| Capa de Verificación | Estado |
| :--- | :--- |
| Pruebas release del workspace Rust (`--locked --features rook-worker/v8-heap-sandbox`) | **533 / 533 aprobadas** |
| `cargo clippy --workspace --all-targets -- -D warnings` y `cargo fmt --check` | **0 advertencias** |
| Suite de integración end-to-end (`scripts/check_next_level.py`) | **115 / 115 aprobadas** |
| Compatibilidad MCP `2024-11-05` (`scripts/check_mcp.py`) | **65 / 65 aprobadas** |
| Suite Fetch, CORS, Abort y Quota (`scripts/check_fetch.py`) | **42 / 42 aprobadas** |
| Fuzzing multi-crate (DOM, CSS, Layout, A11y, Markdown, PDF) | **500 / 500 (0 fallos)** |
| Introspección MCP Docker en Glama (`protocolVersion: 2025-11-25`) | **32 / 32 herramientas verificadas** |

---

## 7. Capacidades para Agentes e Inicio Rápido

### 7.1. 32 Herramientas MCP Nativas (`rook mcp`)
Rook implementa nativamente el estándar stdio MCP `2025-11-25` sin dependencias externas en cinco grupos:

1. **Sesión y Navegación:** `rook_session_create`, `rook_session_close`, `rook_navigate`, `rook_open_frame`, `rook_history`, `rook_load`, `rook_set_viewport`, `rook_scroll`, `rook_wait`.
2. **ARIA e Interacciones:** `rook_inspect_a11y` (referencias directas `e1`, `e2`, ...), `rook_click`, `rook_click_at`, `rook_fill`, `rook_focus`, `rook_press_key`, `rook_type_text`, `rook_select_text`, `rook_select_option`, `rook_hover`.
3. **Extracción Estructurada:** `rook_extract_markdown`, `rook_extract_metadata` (Open Graph, JSON-LD, feeds), `rook_extract`, `rook_snapshot`, `rook_evaluate`.
4. **Renderizado y PDF Vectorial:** `rook_render_png`, `rook_read_png`, `rook_render_svg`, `rook_render_pdf` (PDF 1.4 vectorial nativo).
5. **Política de Red y Diagnóstico:** `rook_set_request_policy`, `rook_console_logs`, `rook_network_log`, `rook_diagnose` (clasifica bloqueos 403/429, dependencias JS y pistas de compatibilidad).

Fuera de MCP, Rook incluye un **Demonio CLI Persistente** (`5.64 - 6.20 ms` p50), SDKs para **Python** y **TypeScript**, soporte HTTP/SOCKS5 proxy y perfiles de compatibilidad.

### 7.2. Inicio Rápido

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

**Configuración de Cliente MCP (Claude Desktop, Cursor, Windsurf):**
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

## 8. Compensaciones y Hoja de Ruta

Rook está enfocado en la navegación de agentes de IA, extracción limpia de contenido, automatización de formularios y ejecución segura de DOM/JavaScript. No pretende sustituir a navegadores de escritorio completos para reproducción de vídeo DRM, gráficos WebGL/WebGPU avanzados, extensiones de navegador o pruebas visuales píxel a píxel sobre el compositor de Chromium. Cuando un flujo exige un compositor GPU completo, Playwright + Chromium sigue siendo la opción adecuada.

**Previsto para `v1.0.1` y siguientes versiones:**
- Tap oficial de Homebrew para macOS y Linux.
- Binarios precompilados para Linux `arm64`.
- Ampliación continua de compatibilidad CSS/DOM según comentarios reales de la comunidad.

**Repositorio:** https://github.com/liongpu/rook · **Licencia:** MIT / Apache-2.0
