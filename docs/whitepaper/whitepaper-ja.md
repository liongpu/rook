<div align="center">

# Rook 1.0.0 技術ホワイトペーパー

**AI エージェント向けに設計された Rust 製 OS サンドボックス・ヘッドレスブラウザ**

<p>
  <a href="README.md">English</a> ·
  <a href="whitepaper-vi.md">Tiếng Việt</a> ·
  <a href="whitepaper-zh.md">简体中文</a> ·
  <b>日本語</b> ·
  <a href="whitepaper-ko.md">한국어</a> ·
  <a href="whitepaper-es.md">Español</a>
</p>

<p>
  <a href="../../README-ja.md">日本語 README</a> ·
  <a href="https://github.com/liongpu/rook/releases/tag/v1.0.0">v1.0.0 リリース</a> ·
  <a href="https://glama.ai/mcp/servers/liongpu/rook">Glama MCP 掲載ページ</a> ·
  <a href="../../SECURITY.md">セキュリティポリシー</a>
</p>

</div>

---

## 1. エグゼクティブサマリー

Rook は、AI エージェント、Model Context Protocol (MCP) クライアント、および自動化ワークフローのために設計された、V8 JavaScript エンジン内蔵のオープンソース Rust 製ヘッドレスブラウザです。フルサイズのデスクトップブラウザを起動する Playwright や Puppeteer ラッパーとは異なり、Rook は Chromium・WebKit・Node.js に一切依存しない独立したネイティブバイナリ対（`rook` と `rook-worker`）として動作します。

Apple Silicon macOS 上で OS サンドボックスと V8 Heap Sandbox を有効にした 288 回の同一ローカル HTTP ワークフロー計測において、Rook 1.0.0 は **プロセスツリー中央値 RAM 30.4 MiB**（Chrome 159 の 1/36、Firefox 162 の 1/60）、**中央値 p50 レイテンシ 5.06 ms**（スループット **240.0 wf/s**）を達成し、レイアウト認識型プロンプトインジェクション対策を備えた **32 種類のネイティブ MCP `2025-11-25` ツール**を提供します。

Rook は **MIT / Apache-2.0** のデュアルライセンスで公開されており、**macOS (`arm64`)**、**Linux (`x86_64`)**、**Windows (`x86_64`)** 向けビルド済みバイナリと **Docker** 構成を提供しています。

---

## 2. 課題認識

デスクトップブラウザ自動化を用いて AI エージェントを Web に接続する場合、主に 4 つの技術的ボトルネックが発生します。

1. **メモリと CPU の壁:** ヘッドレス Chromium や Firefox の 1 プロセスツリーだけで 1.1 GiB から 2.3 GiB の RSS メモリを消費します。10 セッションを並列実行するだけで開発機や小型 VPS のメモリが枯渇します。
2. **CSS や Unicode に潜む間接プロンプトインジェクション:** 悪意あるページは `opacity: 0`、`font-size: 0`、画面外座標、`clip-path`、`transform: scale(0)`、または不可視 Unicode Tag 文字（`U+E0000..=U+E007F`）を用いて人間の目から指示を隠蔽できます。生 HTML のみを抽出するスクレイパーはこれらをそのまま LLM に渡してしまいます。
3. **ホスト環境へのセキュリティリスク:** 隔離の弱い実行環境で信頼できない URL を開くと、`localhost` や RFC1918 プライベート網、クラウドメタデータ（`169.254.169.254`）への SSRF、平文 Cookie ディレクトリの露出、JS エンジン脆弱性の悪用リスクが高まります。
4. **運用構成の複雑さ:** Node.js/Python、Playwright、数百 MB のブラウザバイナリ、外部 MCP ラッパー、Markdown 変換ライブラリ、PDF 生成器を個別に管理する必要があります。

---

## 3. 2 プロセス・システムアーキテクチャ

Rook は信頼境界を 2 つの独立した OS プロセスに厳格分離しています。

<div align="center">
  <img src="../assets/architecture.svg" alt="Rook のブローカーとサンドボックスワーカーの 2 プロセス構成" width="100%" />
</div>

### 3.1. 信頼ブローカープロセス（`rook`）
- CLI、ウォームデーモン（`0600` Unix ドメインソケット）、およびネイティブ stdio MCP `2025-11-25` サーバーを実行します。
- 送信ネットワークポリシー、リダイレクト検証、およびプロキシ経路（HTTP CONNECT、SOCKS5、SOCKS5H）を統制します。
- 永続プロファイルを **AES-256-GCM**（`0600`、ブローカー内でのみ復号）で暗号化管理します。
- ワーカー起動前に `stderr` より大きい継承ファイルディスクリプタをすべて閉じます。

### 3.2. サンドボックスワーカープロセス（`rook-worker`）
- 純 Rust 製 Web エンジン（HTML5 パーサー、DOM、CSS カスケード、Flexbox/Grid レイアウト、ARIA ツリー構築、Markdown/メタデータ抽出、外部依存ゼロのベクター PDF 1.4 生成）を実行します。
- 信頼できない JavaScript を **V8 Heap Sandbox** 有効の埋め込み V8 Isolate 上で実行します。
- 任意のファイルアクセス権、直接ソケット送信権、子プロセス生成権を一切持ちません。

### 3.3. クロスプラットフォーム配布
- **macOS (`arm64`):** Seatbelt と V8 Heap Sandbox を備えたスタンドアロン配布（圧縮約 24.1 MB）。
- **Linux (`x86_64`):** `libc.so.6` と `libm.so.6` のみに動的リンク（圧縮約 26.5 MB）。X11・Wayland・GTK は不要です。
- **Windows (`x86_64`):** Win32 AppContainer、Job Object、`BCryptGenRandom` を用いたネイティブ配布（圧縮約 24.5 MB）。
- **ビルドパス保護:** `--remap-path-prefix` によりバイナリ内のローカルパス混入をゼロに検証しています。

---

## 4. 多層防御セキュリティモデル

Rook はすべての Web ページを敵対的入力とみなし、3 OS すべてで多層隔離を適用します。

### 4.1. OS サンドボックス

| OS | `rook-worker` 隔離機構 | 能動検証プローブ（`rook sandbox-check`） |
| :--- | :--- | :---: |
| **macOS** | Seatbelt（`sandbox-exec`）によるファイル・ソケット・子プロセス遮断 + **V8 Heap Sandbox**。 | **25 / 25 合格** |
| **Linux** | **Landlock LSM**（`chdir("/")`、`/proc/self` ワイルドカード除外）+ **`seccomp-bpf`** により `io_uring`、`bpf`、`userfaultfd`、`perf_event_open`、`memfd_create`、`unshare`、`setns`、`process_vm_readv/writev`、`keyctl`、`kexec_*`、ソケットオプション系を遮断し、`x32` ABI システムコールを即時終了（`nr >= 0x4000_0000` -> `SECCOMP_RET_KILL_PROCESS`）+ `fd > 2` クローズ。 | **24 / 24 合格** |
| **Windows** | ゼロ権限 **AppContainer** + **Job Object**（`ActiveProcessLimit=1`、`KILL_ON_JOB_CLOSE`、`UILIMIT_ALL`）+ `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` + **悪用緩和ポリシー**（DEP、SEHOP、Heap Terminate、Bottom-Up / High-Entropy ASLR、Strict Handle Checks、Extension Point Disable、Image Load No Remote / No Low Label）。 | **24 / 24 合格** |

### 4.2. SSRF およびプロトコル防御
- ワーカーからの直接ソケット接続を遮断し、すべての通信をブローカー経由にします。
- `Policy::validate_proxy_target()` により直接アクセス・リダイレクト・`--proxy` の各ホップで宛先を検証し、`localhost`、ループバック（`127.0.0.0/8`、`::1`、`::ffff:127.0.0.1`）、RFC1918 プライベート IP、CGNAT、`.local`/`.internal`、およびクラウドメタデータ（`169.254.169.254`）を遮断します。
- HTTP CONNECT と HTTP/1.1 処理で RFC 9110 トークン検証と `CR`/`LF`/`NUL` 拒否を徹底し、CRLF インジェクションとリクエストスマグリングを防止します。

### 4.3. ローカルデータとデーモン保護
- 永続プロファイル（`--profile`）は **AES-256-GCM**（`0600`）で保護し、シンボリックリンク拒否と `O_EXCL` + ランダム 16 桁 hex 一時ファイルにより TOCTOU 競合を防ぎます。
- ウォームデーモンは `bind()` 前に親ディレクトリの所有者限定権限（`0700`）を強制し、シンボリックリンク先を拒否します。

---

## 5. レイアウト認識型プロンプトインジェクション対策

<div align="center">
  <img src="../assets/anti-prompt-injection.svg" alt="Rook のレイアウト認識型プロンプトインジェクションフィルタリング" width="100%" />
</div>

Rook は Markdown や ARIA スナップショットを出力する前に、Rust 側で CSS カスケードと Flexbox/Grid の幾何計算を実行し、実際に可視なテキストのみを抽出します。以下の 6 種類の隠しテキスト攻撃を自動除外します。

1. **可視性抑止:** `display: none`、`visibility: hidden`、`opacity: 0`。
2. **ゼロサイズ・クリッピング:** `font-size: 0`、幅・高さゼロ、`clip-path`、`clip`、`transform: scale(0)`。
3. **画面外配置:** ビューポート外へ負座標で押し出された要素。
4. **非表示セマンティック領域:** `aria-hidden="true"`、`<template>`、HTML コメント。
5. **背景色と同化させた低コントラスト偽装。**
6. **不可視 Unicode スマグリング:** Unicode Tag ブロック（`U+E0000..=U+E007F`）、Bidi 制御文字（`U+202A..=U+202E`、`U+2066..=U+2069`）、ゼロ幅ステルス文字。

---

## 6. 5 ブラウザ比較ベンチマーク

<div align="center">
  <img src="../assets/benchmark-4-browsers.svg" alt="Rook と Firefox 162、Chrome 159、Opera 142、Apple Safari 27.3.1 のベンチマーク比較" width="100%" />
</div>

### 6.1. 同一ローカル HTTP ワークフロー計測（Apple Silicon macOS）

CSS カスケード（`cascade-3`、`cascade-1539`）、DOM 属性クエリ（`inventory-3`、`inventory-195`）、`MutationObserver`（`observer-3`、`observer-195`）の 6 ワークフローで 5 ブラウザを比較しました。各ブラウザ **288 回実行**（各プロファイルあたりレイテンシ 15 回、RSS 計測 3 回、10 連スループット 3 セット）し、プロセスツリー全体の CPU と RSS を計測しています。Rook は全試行で macOS `sandbox-exec` と V8 Heap Sandbox を有効化しています。

| ブラウザ | プロトコル | 正答率 | 中央値 p50 | 中央値 p95 | ツリー CPU | ツリー RSS | スループット |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Rook 1.0.0** *(Strict Sandbox)* | Native MCP | **288 / 288** | **5.06 ms** | **6.31 ms** | **4.92 ms** | **30.4 MiB** | **240.0 wf/s** |
| **Mozilla Firefox 162.0.2** | WebDriver BiDi | 288 / 288 | 9.34 ms *(1.8x)* | 16.20 ms *(2.6x)* | 23.86 ms *(4.8x)* | 1,824.8 MiB *(60x)* | 128.1 wf/s |
| **Google Chrome 159.0** | CDP Pipe | 288 / 288 | 10.62 ms *(2.1x)* | 14.06 ms *(2.2x)* | 25.38 ms *(5.2x)* | 1,090.0 MiB *(36x)* | 124.4 wf/s |
| **Opera 142.0** | CDP Pipe | 288 / 288 | 12.62 ms *(2.5x)* | 17.94 ms *(2.8x)* | 36.91 ms *(7.5x)* | 2,279.0 MiB *(75x)* | 91.7 wf/s |
| **Apple Safari 27.3.1** | WebDriver (`safaridriver`) | 288 / 288 | 22.55 ms *(4.5x)* | 37.66 ms *(6.0x)* | 50.00 ms *(10.2x)* | 307.5 MiB *(10.1x)* | 39.2 wf/s |

> Safari 27.3.1 に関する注記: Safari にはヘッドレスモードがないため、`safaridriver` は W3C WebDriver 経由で可視 WebKit ウィンドウを制御します。RSS には `Safari.app`、`safaridriver`、および `com.apple.WebKit.*` ヘルパープロセスの合計を含みます。

### 6.2. 継続的検証マトリクス

| 検証項目 | 結果 |
| :--- | :--- |
| Rust ワークスペース Release テスト（`--locked --features rook-worker/v8-heap-sandbox`） | **533 / 533 合格** |
| `cargo clippy --workspace --all-targets -- -D warnings` / `cargo fmt --check` | **警告 0 件** |
| E2E 統合テスト（`scripts/check_next_level.py`） | **115 / 115 合格** |
| MCP `2024-11-05` 後方互換テスト（`scripts/check_mcp.py`） | **65 / 65 合格** |
| Fetch・CORS・Abort・Quota テスト（`scripts/check_fetch.py`） | **42 / 42 合格** |
| マルチクレート・ファジング（DOM / CSS / Layout / A11y / Markdown / PDF） | **500 / 500（クラッシュ 0）** |
| Glama Docker MCP イントロスペクション（`protocolVersion: 2025-11-25`） | **32 / 32 ツール検証済み** |

---

## 7. エージェント機能とクイックスタート

### 7.1. 32 種類のネイティブ MCP ツール（`rook mcp`）
外部依存ゼロで MCP `2025-11-25`（stdio）をネイティブ実装しています。

1. **セッション・ナビゲーション:** `rook_session_create`、`rook_session_close`、`rook_navigate`、`rook_open_frame`、`rook_history`、`rook_load`、`rook_set_viewport`、`rook_scroll`、`rook_wait`。
2. **ARIA・操作系:** `rook_inspect_a11y`（直接操作用 ref `e1`、`e2`... を返却）、`rook_click`、`rook_click_at`、`rook_fill`、`rook_focus`、`rook_press_key`、`rook_type_text`、`rook_select_text`、`rook_select_option`、`rook_hover`。
3. **構造化データ抽出:** `rook_extract_markdown`、`rook_extract_metadata`（Open Graph、JSON-LD、フィード）、`rook_extract`、`rook_snapshot`、`rook_evaluate`。
4. **レンダリング・ベクター PDF:** `rook_render_png`、`rook_read_png`、`rook_render_svg`、`rook_render_pdf`（ネイティブ PDF 1.4）。
5. **ネットワークポリシー・診断:** `rook_set_request_policy`、`rook_console_logs`、`rook_network_log`、`rook_diagnose`（403/429 ブロック要因・JS 要件・互換ヒントを自動分類）。

MCP 以外にも、**ウォーム CLI デーモン**（`5.64 - 6.20 ms` p50）、**Python** / **TypeScript** SDK、HTTP/SOCKS5 プロキシ、互換プロファイルを備えています。

### 7.2. クイックスタート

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

**MCP クライアント設定（Claude Desktop / Cursor / Windsurf）:**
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

## 8. トレードオフと今後のロードマップ

Rook は AI エージェントの Web 閲覧、クリーンなテキスト抽出、フォーム操作、安全な DOM/JavaScript 実行に特化しています。DRM 動画再生、高度な WebGL/WebGPU 描画、ブラウザ拡張機能、あるいは Chromium コンポジタに依存するピクセル単位のビジュアルテストを置き換えるものではありません。フル GPU コンポジタが必要な用途には Playwright + Chromium の併用が適しています。

**`v1.0.1` 以降の予定:**
- macOS・Linux 向け公式 Homebrew tap の提供。
- Linux `arm64` 向けビルド済みバイナリの追加。
- 実運用のフィードバックに基づく CSS/DOM 互換性の継続改善。

**リポジトリ:** https://github.com/liongpu/rook · **ライセンス:** MIT / Apache-2.0
