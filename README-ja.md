<div align="center">

<img src="docs/assets/rook-hero.svg" alt="Rook: AIエージェント向けRust製OSサンドボックスブラウザ" width="100%" />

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
 <b>日本語</b> ·
 <a href="README-ko.md">한국어</a> ·
 <a href="README-es.md">Español</a>
</p>

<p>
 <a href="docs/whitepaper/whitepaper-ja.md"><b>技術ホワイトペーパー (Whitepaper)</b></a>
</p>

</div>

---

## 概要

**Rook** は、AIエージェント・自動抽出・MCPワークフロー・決定論的テストのために、Rustでゼロから実装したOSサンドボックス対応ヘッドレスブラウザです。JavaScript/WebAssembly実行には V8 + V8 Heap Sandbox を採用しています。

ChromiumやPlaywrightのラッパーではなく、HTML5パーサ・アリーナDOM・CSSカスケード・Flex/Gridレイアウト・アクセシビリティツリー・Markdown/メタデータ抽出・ネイティブPNG/SVG/ベクターPDF 1.4レンダラーをすべてRustで実装し、各ページを新しいV8 IsolateとOSプロセスサンドボックスに隔離します。

---

## ベンチマーク

<div align="center">
 <img src="docs/assets/benchmark-4-browsers.svg" alt="Rook vs Safari 27.3 vs Chrome 159 vs Firefox 162 vs Opera 142 ベンチマーク" width="100%" />
</div>

### 主要ブラウザ比較（Apple Silicon macOS）

同一のローカルHTTPフィクスチャ6種（CSSカスケード・DOM属性検索・`MutationObserver`、各ブラウザ288回実行）でプロセスツリー全体のCPUとRSSを計測。Rookは全試行で macOS `sandbox-exec` と V8 Heap Sandbox を有効化しています。

| ブラウザ | プロトコル | 正答率 | 中央値 p50 | 中央値 p95 | 中央値CPU | 中央値RSS | スループット |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(厳格サンドボックス)* | ネイティブMCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8倍)* | 16.20 ms *(2.6倍)* | 23.86 ms *(4.8倍)* | 1,824.8 MiB *(60倍)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1倍)* | 14.06 ms *(2.2倍)* | 25.38 ms *(5.2倍)* | 1,090.0 MiB *(36倍)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5倍)* | 17.94 ms *(2.8倍)* | 36.91 ms *(7.5倍)* | 2,279.0 MiB *(75倍)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5倍)* | 37.66 ms *(6.0倍)* | 50.00 ms *(10.2倍)* | 307.5 MiB *(10.1倍)* | 39.2 wf/s |

*Safariについて：Safariはヘッドレスモードを持たないため、リモートオートメーションを有効にしたうえで `safaridriver` 経由の通常WebKitウィンドウを計測しています（RSSは `Safari.app`・`safaridriver`・`com.apple.WebKit.*` の合計）。*

- **継続的検証**：Rustテスト **533/533** · Clippy `-D warnings` **0件** · 統合E2E **115/115** · MCP `2024-11-05` **65/65** · Fetch/CORS **42/42** · サンドボックスプローブ **25/25** · ファズテスト **500/500**（クラッシュ0件）。

---

## AIエージェント向け機能

<div align="center">
 <img src="docs/assets/anti-prompt-injection.svg" alt="Rook レイアウト認識型プロンプトインジェクション対策" width="100%" />
</div>

- **レイアウト認識型プロンプトインジェクション除去**：RustのCSS・レイアウト計算段階で6種類の隠しテキスト（`opacity: 0`・背景同色・`<= 1px`極小文字・画面外`-9999px`・`0×0 overflow:hidden`・`hidden`/`inert`/`aria-hidden`）を自動除外し、監査シグナルを返します。
- **ARIAツリー＋直接操作`ref`**（`rook_inspect_a11y`）、**クリーンMarkdown抽出**（`rook_extract_markdown`）、**構造化メタデータ**（`rook_extract_metadata`：JSON-LD/OG/Twitter/RSS/モーダル検出）、**ベクターPDF 1.4出力**（`rook_render_pdf`）。
- **ユーザー制御トランスポート＆誠実な診断**：`--proxy`（HTTP/HTTPS/SOCKS5/SOCKS5H、Cloudflare WARP `socks5://127.0.0.1:40000`対応）、`--compat-profile standard`（HTTPヘッダとV8 `navigator`を同期）、`ETag/304`キャッシュ、`429 Retry-After`待機、`rook_diagnose`（CAPTCHA回避は行わず誠実に分類・通知）。
- **AES-256-GCM暗号化プロファイル（`--profile`）**、**ウォームサンドボックスCLIデーモン（`rook daemon`、~5.6–6.2 ms）**、依存ゼロの **Python / TypeScript SDK**。

---

## クイックスタート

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

### MCP Server・Agent Skill・LLMプロンプト（32ツール）

```bash
# Agent Skill をインストール（Claude Code / Codex / Cursor / Windsurf / Antigravity）
npx skills add liongpu/rook

# Claude Code / Codex CLI へ接続
claude mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
codex mcp add rook -- /path/to/rook/target/rook-stall-strict/release/rook mcp --compat-profile standard --profile default
```

- Agent Skill: [`skills/rook-browser/SKILL.md`](skills/rook-browser/SKILL.md) · LLMプロンプト: [`prompts/rook-agent-prompt.md`](prompts/rook-agent-prompt.md) · [`llms.txt`](llms.txt)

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

## セキュリティアーキテクチャ

<div align="center">
 <img src="docs/assets/architecture.svg" alt="Rook 2プロセスサンドボックスアーキテクチャ" width="100%" />
</div>

- **信頼ブローカー（`rook`）**：固定`rustls` TLS・SSRF防御・プロキシ・Cookie・AES-256-GCMプロファイル・10 ms監視（CPU 30秒 / RSS 256 MiB / 実行期限 250 ms）。
- **サンドボックスワーカー（`rook-worker`）**：ネットワーク・ファイル・子プロセス権限なし。ナビゲーションごとに新しいV8 Isolate（32 MiB上限）を生成します。

[MITライセンス](LICENSE)で公開されています。詳細な仕様と適用範囲は [README.md](README.md) と [docs/](docs/) をご参照ください。
