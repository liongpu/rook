# Changelog

All notable changes to Rook follow [Semantic Versioning](https://semver.org/) (`MAJOR.MINOR.PATCH`).

## [1.0.0] - 2026-12-27

### Added
- **Pure-Rust Browser Core + V8 Heap Sandbox**: HTML5 parser, arena DOM, Shadow DOM, CSS cascade, Flex/Grid layout, and native PNG/SVG/Vector PDF 1.4 renderers isolated in an OS-sandboxed `rook-worker` (`25/25` active probes via `rook sandbox-check`).
- **Agent-Native Perception & Prompt-Injection Shield**: Layout-aware `rook_inspect_a11y` (visible ARIA tree + direct action `ref`s + 6 hidden-text attack vectors), clean Markdown extraction (`rook_extract_markdown` / `--markdown`), and structured metadata (`rook_extract_metadata` / `--metadata` for JSON-LD, OpenGraph, Twitter Cards, canonical, RSS/Atom, and modal detection).
- **MCP `2025-11-25` (32 tools)** with full backwards compatibility for **`2024-11-05` (22 tools)**.
- **User-Controlled Transport Policy & Honest Diagnostics**: Explicit `--proxy` (HTTP, HTTPS `CONNECT`, SOCKS5, SOCKS5H), `--compat-profile default|standard` (synchronized HTTP headers and V8 `navigator`), bounded `ETag`/`304` cache, polite `429`/`503` `Retry-After` handling, and `rook_diagnose`.
- **Encrypted Persistent Profiles & Warm Sandboxed CLI Daemon**: Broker-side AES-256-GCM encrypted cookie/storage profiles (`0600`) and Unix-socket warm daemon (`~5.6–6.2 ms` p50 with fresh V8 isolate per run).
- **Zero-Dependency SDKs**: Playwright-style Python (`sdk/python/rook_browser`) and TypeScript/ESM (`sdk/typescript/rook-browser`) client libraries.
- **Linux OS Sandbox Foundation**: `posix_spawn` FD isolation, Landlock read-only lists, and `seccomp-bpf` filter bytecode for `x86_64` and `aarch64`.
- **Multilingual Documentation**: English, Vietnamese, Simplified Chinese, Japanese, Korean, and Spanish READMEs with light vector architecture and 4-browser mainstream benchmark charts.
