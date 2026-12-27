/**
 * Zero-dependency ESM/TypeScript SDK for Rook over MCP 2025-11-25 stdio.
 */
import { spawn } from "node:child_process";
import { writeFile } from "node:fs/promises";
import { gunzipSync } from "node:zlib";

export class RookError extends Error {
  constructor(message) {
    super(message);
    this.name = "RookError";
  }
}

export class RookBrowser {
  constructor(options = {}) {
    this.binary = options.binary ?? "rook";
    this.allowLoopbackOrigins = options.allowLoopbackOrigins ?? [];
    this.profile = options.profile ?? null;
    this.profileDir = options.profileDir ?? null;
    this.proxy = options.proxy ?? null;
    this.compatProfile = options.compatProfile ?? null;
    this.userAgent = options.userAgent ?? null;
    this.acceptLanguage = options.acceptLanguage ?? null;
    this.protocolVersion = options.protocolVersion ?? "2025-11-25";
    this._proc = null;
    this._seq = 0;
    this._buf = "";
    this._stderr = "";
    this._pending = new Map();
    this.tools = new Map();
    this.serverInfo = {};
  }

  async start() {
    if (this._proc) return this;
    const args = ["mcp"];
    for (const origin of this.allowLoopbackOrigins) {
      args.push("--allow-loopback-origin", origin);
    }
    if (this.profile) args.push("--profile", this.profile);
    if (this.profileDir) args.push("--profile-dir", this.profileDir);
    if (this.proxy) args.push("--proxy", this.proxy);
    if (this.compatProfile) args.push("--compat-profile", this.compatProfile);
    if (this.userAgent) args.push("--user-agent", this.userAgent);
    if (this.acceptLanguage) args.push("--accept-language", this.acceptLanguage);
    const proc = spawn(this.binary, args, { stdio: ["pipe", "pipe", "pipe"] });
    this._proc = proc;
    proc.stdout.setEncoding("utf8");
    proc.stderr.setEncoding("utf8");
    proc.stderr.on("data", (chunk) => {
      this._stderr = (this._stderr + chunk).slice(-4096);
    });
    proc.stdout.on("data", (chunk) => {
      this._buf += chunk;
      let nl;
      while ((nl = this._buf.indexOf("\n")) >= 0) {
        const line = this._buf.slice(0, nl);
        this._buf = this._buf.slice(nl + 1);
        if (!line.trim()) continue;
        const msg = JSON.parse(line);
        if (msg.id === undefined) continue;
        const waiter = this._pending.get(msg.id);
        if (!waiter) continue;
        this._pending.delete(msg.id);
        if (msg.error) {
          waiter.reject(new RookError(`MCP error ${msg.error.code}: ${msg.error.message}`));
        } else {
          waiter.resolve(msg.result);
        }
      }
    });
    proc.on("close", (code) => {
      const err = new RookError(`rook mcp exited (code ${code}): ${this._stderr.trim()}`);
      for (const waiter of this._pending.values()) waiter.reject(err);
      this._pending.clear();
    });

    const init = await this._rpc("initialize", {
      protocolVersion: this.protocolVersion,
      capabilities: {},
      clientInfo: { name: "rook-browser-ts", version: "1.0.0" },
    });
    this.serverInfo = init.serverInfo ?? {};
    this._notify("notifications/initialized", {});
    const listed = await this._rpc("tools/list", {});
    for (const tool of listed.tools ?? []) {
      this.tools.set(tool.name, tool);
    }
    return this;
  }

  _notify(method, params) {
    this._proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n");
  }

  _rpc(method, params) {
    const id = ++this._seq;
    return new Promise((resolve, reject) => {
      this._pending.set(id, { resolve, reject });
      this._proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  }

  async callTool(name, args = {}) {
    const res = await this._rpc("tools/call", { name, arguments: args });
    const text = res.content[0].text;
    const payload = JSON.parse(text);
    if (res.isError) {
      throw new RookError(payload.error ?? payload.page?.error ?? text);
    }
    return payload;
  }

  async newPage(url = null, options = {}) {
    const args = {
      scripting_enabled: options.scriptingEnabled ?? true,
      automatic_frames: options.automaticFrames ?? true,
      capture_snapshot: options.captureSnapshot ?? true,
    };
    if (url !== null) args.url = url;
    const res = await this.callTool("rook_session_create", args);
    return new RookPage(this, res.session, res);
  }

  async close() {
    if (!this._proc) return;
    const proc = this._proc;
    this._proc = null;
    await new Promise((resolve) => {
      proc.once("close", resolve);
      proc.stdin.end();
      setTimeout(() => {
        try {
          proc.kill();
        } catch {}
        resolve();
      }, 3000).unref();
    });
  }
}

export class RookPage {
  constructor(browser, sessionId, lastResponse = null) {
    this._browser = browser;
    this.sessionId = sessionId;
    this.lastResponse = lastResponse;
  }

  async _call(tool, params = {}) {
    const args = { session: this.sessionId };
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== null) args[k] = v;
    }
    const res = await this._browser.callTool(tool, args);
    this.lastResponse = res;
    return res;
  }

  close() {
    return this._browser.callTool("rook_session_close", { session: this.sessionId });
  }
  goto(url, { captureSnapshot = true } = {}) {
    return this._call("rook_navigate", { url, capture_snapshot: captureSnapshot });
  }
  loadHtml(html, { url } = {}) {
    return this._call("rook_load", { html, url });
  }
  setViewport(width, height) {
    return this._call("rook_set_viewport", { width, height });
  }
  snapshot(cursor) {
    return this._call("rook_snapshot", { cursor });
  }
  async a11y({ visibleOnly = true } = {}) {
    const res = await this._call("rook_inspect_a11y", { visible_only: visibleOnly });
    return res.a11y;
  }
  async markdown({ selector } = {}) {
    const res = await this._call("rook_extract_markdown", { selector });
    return res.markdown;
  }
  async metadata() {
    const res = await this._call("rook_extract_metadata");
    return res.metadata;
  }
  diagnose() {
    return this._call("rook_diagnose");
  }
  async evaluate(source, { awaitPromise = false, timeoutMs = 2000, captureSnapshot = false } = {}) {
    const params = { source, capture_snapshot: captureSnapshot };
    if (awaitPromise) {
      params.await_promise = true;
      params.timeout_ms = timeoutMs;
    }
    const res = await this._call("rook_evaluate", params);
    return res.page.result;
  }
  click(ref) {
    return this._call("rook_click", { ref });
  }
  hover(ref) {
    return this._call("rook_hover", { ref });
  }
  fill(ref, value) {
    return this._call("rook_fill", { ref, value });
  }
  selectOption(ref, { value, label, index } = {}) {
    return this._call("rook_select_option", { ref, value, label, index });
  }
  async waitFor({ selector, text, textGone, networkIdle = false, timeoutMs = 1000 } = {}) {
    const params = { timeout_ms: timeoutMs };
    if (selector !== undefined) params.selector = selector;
    if (text !== undefined) params.text = text;
    if (textGone !== undefined) params.text_gone = textGone;
    if (networkIdle) params.network_idle = true;
    const res = await this._call("rook_wait", params);
    return Boolean(res.condition_met);
  }
  async consoleLogs({ clear = false } = {}) {
    const res = await this._call("rook_console_logs", { clear });
    return res.lines ?? [];
  }
  async networkLog({ clear = false } = {}) {
    const res = await this._call("rook_network_log", { clear });
    return res.entries ?? [];
  }
  async setRequestPolicy({ blockResourceTypes = [], blockUrlPatterns = [] } = {}) {
    const res = await this._call("rook_set_request_policy", {
      block_resource_types: blockResourceTypes,
      block_url_patterns: blockUrlPatterns,
    });
    return res.policy;
  }
  async screenshot(outputPath = null) {
    const res = await this._call("rook_render_png");
    const meta = JSON.parse(res.page.result);
    const chunks = [];
    let offset = 0;
    const chunkSize = meta.chunk_bytes ?? 32768;
    while (offset < meta.bytes) {
      const length = Math.min(chunkSize, meta.bytes - offset);
      const part = await this._call("rook_read_png", { frame: meta.frame, offset, length });
      chunks.push(Buffer.from(JSON.parse(part.page.result).data, "base64"));
      offset += length;
    }
    const buf = Buffer.concat(chunks);
    if (outputPath) await writeFile(outputPath, buf);
    return buf;
  }
  async svg(outputPath = null) {
    const res = await this._call("rook_render_svg");
    const env = JSON.parse(res.page.result);
    const buf = gunzipSync(Buffer.from(env.data, "base64"));
    if (outputPath) await writeFile(outputPath, buf);
    return buf;
  }
  async pdf(outputPath = null) {
    const res = await this._call("rook_render_pdf");
    const env = JSON.parse(res.page.result);
    const buf = Buffer.from(env.data, "base64");
    if (outputPath) await writeFile(outputPath, buf);
    return buf;
  }
}
