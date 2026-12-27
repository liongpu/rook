export class RookError extends Error {}

export interface RookBrowserOptions {
  binary?: string;
  allowLoopbackOrigins?: string[];
  profile?: string;
  profileDir?: string;
  proxy?: string;
  compatProfile?: "default" | "standard";
  userAgent?: string;
  acceptLanguage?: string;
  protocolVersion?: string;
}

export interface AccessDiagnostic {
  status_class: string;
  http_status?: number;
  recommended_action: string;
  retry_after_seconds?: number;
  challenge_provider?: string;
  cache_hit: boolean;
  via_proxy: boolean;
  compat_profile: string;
  detail?: string;
}

export interface PageMetadata {
  title: string;
  canonical?: string;
  description?: string;
  open_graph: Record<string, string>;
  twitter: Record<string, string>;
  json_ld: unknown[];
  feeds: Array<{ rel: string; kind: string; title?: string; href: string }>;
  meta_refresh?: string;
  modal_overlay_suspected: boolean;
}

export interface A11yNode {
  id: number;
  ref: string;
  tag: string;
  role: string;
  name: string;
  visible: boolean;
  in_viewport: boolean;
  bounds?: [number, number, number, number];
  focused?: boolean;
  hovered?: boolean;
  disabled?: boolean;
  checked?: boolean;
  expanded?: boolean;
  selected?: boolean;
  required?: boolean;
  level?: number;
  value?: string;
  href?: string;
}

export interface HiddenTextSignal {
  node: number;
  tag: string;
  reason: string;
  text_bytes: number;
  preview: string;
}

export interface A11yReport {
  title: string;
  viewport: [number, number];
  visible_only: boolean;
  nodes: A11yNode[];
  truncated: boolean;
  hidden_text_count: number;
  hidden_text_signals: HiddenTextSignal[];
}

export interface MarkdownReport {
  title: string;
  markdown: string;
  truncated: boolean;
  word_count: number;
  links_count: number;
  stripped_hidden_nodes: number;
  hidden_text_count: number;
  hidden_text_signals: HiddenTextSignal[];
}

export interface NetworkLogEntry {
  method: string;
  url: string;
  resource_type: string;
  status?: number;
  bytes: number;
  duration_ms: number;
  blocked?: boolean;
  error?: string;
}

export class RookBrowser {
  tools: Map<string, Record<string, unknown>>;
  serverInfo: Record<string, unknown>;
  constructor(options?: RookBrowserOptions);
  start(): Promise<this>;
  callTool(name: string, args?: Record<string, unknown>): Promise<Record<string, unknown>>;
  newPage(
    url?: string | null,
    options?: { scriptingEnabled?: boolean; automaticFrames?: boolean; captureSnapshot?: boolean },
  ): Promise<RookPage>;
  close(): Promise<void>;
}

export class RookPage {
  sessionId: string;
  lastResponse: Record<string, unknown> | null;
  close(): Promise<Record<string, unknown>>;
  goto(url: string, options?: { captureSnapshot?: boolean }): Promise<Record<string, unknown>>;
  loadHtml(html: string, options?: { url?: string }): Promise<Record<string, unknown>>;
  setViewport(width: number, height: number): Promise<Record<string, unknown>>;
  snapshot(cursor?: string): Promise<Record<string, unknown>>;
  a11y(options?: { visibleOnly?: boolean }): Promise<A11yReport>;
  markdown(options?: { selector?: string }): Promise<MarkdownReport>;
  metadata(): Promise<PageMetadata>;
  diagnose(): Promise<{
    session: string;
    diagnostic: AccessDiagnostic | null;
    modal_overlay_suspected: boolean;
    transport: {
      proxy_configured: boolean;
      proxy: string | null;
      compat_profile: string;
      user_agent: string;
      accept_language: string;
    };
  }>;
  evaluate(
    source: string,
    options?: { awaitPromise?: boolean; timeoutMs?: number; captureSnapshot?: boolean },
  ): Promise<string>;
  click(ref: string): Promise<Record<string, unknown>>;
  hover(ref: string): Promise<Record<string, unknown>>;
  fill(ref: string, value: string): Promise<Record<string, unknown>>;
  selectOption(
    ref: string,
    options: { value?: string; label?: string; index?: number },
  ): Promise<Record<string, unknown>>;
  waitFor(options: {
    selector?: string;
    text?: string;
    textGone?: string;
    networkIdle?: boolean;
    timeoutMs?: number;
  }): Promise<boolean>;
  consoleLogs(options?: { clear?: boolean }): Promise<string[]>;
  networkLog(options?: { clear?: boolean }): Promise<NetworkLogEntry[]>;
  setRequestPolicy(options: {
    blockResourceTypes?: string[];
    blockUrlPatterns?: string[];
  }): Promise<{ block_resource_types: string[]; block_url_patterns: string[] }>;
  screenshot(outputPath?: string | null): Promise<Buffer>;
  svg(outputPath?: string | null): Promise<Buffer>;
  pdf(outputPath?: string | null): Promise<Buffer>;
}
