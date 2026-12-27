"""Ergonomic Playwright-style Python client over Rook's native MCP 2025-11-25 stdio transport."""
from __future__ import annotations

import base64
import gzip
import json
import os
from pathlib import Path
import subprocess
from typing import Any


class RookError(RuntimeError):
    """Raised when Rook returns an MCP protocol error or tool failure."""


class RookBrowser:
    """Manages a local `rook mcp` broker process and its isolated browser sessions."""

    def __init__(
        self,
        binary: str | Path = "rook",
        *,
        allow_loopback_origins: list[str] | None = None,
        profile: str | None = None,
        profile_dir: str | Path | None = None,
        proxy: str | None = None,
        compat_profile: str | None = None,
        user_agent: str | None = None,
        accept_language: str | None = None,
        protocol_version: str = "2025-11-25",
        timeout_s: float = 15.0,
    ) -> None:
        self.binary = str(binary)
        self.allow_loopback_origins = list(allow_loopback_origins or [])
        self.profile = profile
        self.profile_dir = str(profile_dir) if profile_dir is not None else None
        self.proxy = proxy
        self.compat_profile = compat_profile
        self.user_agent = user_agent
        self.accept_language = accept_language
        self.protocol_version = protocol_version
        self.timeout_s = timeout_s
        self._proc: subprocess.Popen[bytes] | None = None
        self._seq = 0
        self.tools: dict[str, dict[str, Any]] = {}
        self.server_info: dict[str, Any] = {}

    def start(self) -> RookBrowser:
        if self._proc is not None:
            return self
        cmd = [self.binary, "mcp"]
        for origin in self.allow_loopback_origins:
            cmd.extend(["--allow-loopback-origin", origin])
        if self.profile is not None:
            cmd.extend(["--profile", self.profile])
        if self.profile_dir is not None:
            cmd.extend(["--profile-dir", self.profile_dir])
        if self.proxy is not None:
            cmd.extend(["--proxy", self.proxy])
        if self.compat_profile is not None:
            cmd.extend(["--compat-profile", self.compat_profile])
        if self.user_agent is not None:
            cmd.extend(["--user-agent", self.user_agent])
        if self.accept_language is not None:
            cmd.extend(["--accept-language", self.accept_language])
        self._proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        init = self._rpc(
            "initialize",
            {
                "protocolVersion": self.protocol_version,
                "capabilities": {},
                "clientInfo": {"name": "rook-browser-py", "version": "1.0.0"},
            },
        )
        self.server_info = init.get("serverInfo", {})
        self._notify("notifications/initialized", {})
        listed = self._rpc("tools/list", {})
        self.tools = {t["name"]: t for t in listed.get("tools", [])}
        return self

    def __enter__(self) -> RookBrowser:
        return self.start()

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.close()

    def close(self) -> None:
        if self._proc is None:
            return
        proc = self._proc
        self._proc = None
        try:
            if proc.stdin:
                proc.stdin.close()
        except OSError:
            pass
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5)
        for stream in (proc.stdout, proc.stderr):
            if stream:
                try:
                    stream.close()
                except OSError:
                    pass

    def _notify(self, method: str, params: dict[str, Any]) -> None:
        assert self._proc is not None and self._proc.stdin is not None
        frame = json.dumps({"jsonrpc": "2.0", "method": method, "params": params}).encode() + b"\n"
        self._proc.stdin.write(frame)
        self._proc.stdin.flush()

    def _rpc(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        assert self._proc is not None and self._proc.stdin is not None and self._proc.stdout is not None
        self._seq += 1
        req_id = self._seq
        frame = (
            json.dumps({"jsonrpc": "2.0", "id": req_id, "method": method, "params": params}).encode()
            + b"\n"
        )
        self._proc.stdin.write(frame)
        self._proc.stdin.flush()
        while True:
            line = self._proc.stdout.readline()
            if not line:
                err = self._proc.stderr.read().decode("utf-8", "replace") if self._proc.stderr else ""
                raise RookError(f"rook mcp stdout closed unexpectedly: {err.strip()}")
            msg = json.loads(line)
            if "id" not in msg:
                continue
            if msg["id"] != req_id:
                raise RookError(f"unexpected JSON-RPC id {msg['id']} (expected {req_id})")
            if "error" in msg:
                raise RookError(f"MCP error {msg['error'].get('code')}: {msg['error'].get('message')}")
            return msg["result"]

    def call_tool(self, name: str, arguments: dict[str, Any] | None = None) -> dict[str, Any]:
        res = self._rpc("tools/call", {"name": name, "arguments": arguments or {}})
        text = res["content"][0]["text"]
        payload = json.loads(text)
        if res.get("isError"):
            msg = payload.get("error") or payload.get("page", {}).get("error") or text
            raise RookError(str(msg))
        return payload

    def new_page(
        self,
        url: str | None = None,
        *,
        scripting_enabled: bool = True,
        automatic_frames: bool = True,
        capture_snapshot: bool = True,
    ) -> RookPage:
        args: dict[str, Any] = {
            "scripting_enabled": scripting_enabled,
            "automatic_frames": automatic_frames,
            "capture_snapshot": capture_snapshot,
        }
        if url is not None:
            args["url"] = url
        res = self.call_tool("rook_session_create", args)
        return RookPage(self, res["session"], last_response=res)


class RookPage:
    """High-level controller for one isolated Rook browser session."""

    def __init__(
        self,
        browser: RookBrowser,
        session_id: str,
        *,
        last_response: dict[str, Any] | None = None,
    ) -> None:
        self._browser = browser
        self.session_id = session_id
        self.last_response = last_response

    def _call(self, tool: str, **kwargs: Any) -> dict[str, Any]:
        args = {"session": self.session_id}
        args.update({k: v for k, v in kwargs.items() if v is not None})
        res = self._browser.call_tool(tool, args)
        self.last_response = res
        return res

    def close(self) -> None:
        self._browser.call_tool("rook_session_close", {"session": self.session_id})

    def goto(self, url: str, *, capture_snapshot: bool = True) -> dict[str, Any]:
        return self._call("rook_navigate", url=url, capture_snapshot=capture_snapshot)

    def load_html(self, html: str, *, url: str | None = None) -> dict[str, Any]:
        return self._call("rook_load", html=html, url=url)

    def history(self, delta: int | None = None) -> dict[str, Any]:
        return self._call("rook_history", delta=delta)

    def back(self) -> dict[str, Any]:
        return self.history(-1)

    def forward(self) -> dict[str, Any]:
        return self.history(1)

    def set_viewport(self, width: int, height: int) -> dict[str, Any]:
        return self._call("rook_set_viewport", width=width, height=height)

    def snapshot(self, *, cursor: str | None = None) -> dict[str, Any]:
        return self._call("rook_snapshot", cursor=cursor)

    def a11y(self, *, visible_only: bool = True) -> dict[str, Any]:
        res = self._call("rook_inspect_a11y", visible_only=visible_only)
        return res["a11y"]

    def markdown(self, *, selector: str | None = None) -> dict[str, Any]:
        res = self._call("rook_extract_markdown", selector=selector)
        return res["markdown"]

    def metadata(self) -> dict[str, Any]:
        res = self._call("rook_extract_metadata")
        return res["metadata"]

    def diagnose(self) -> dict[str, Any]:
        return self._call("rook_diagnose")

    def evaluate(
        self,
        source: str,
        *,
        await_promise: bool = False,
        timeout_ms: int = 2000,
        capture_snapshot: bool = False,
    ) -> str:
        args: dict[str, Any] = {
            "source": source,
            "capture_snapshot": capture_snapshot,
        }
        if await_promise:
            args["await_promise"] = True
            args["timeout_ms"] = timeout_ms
        res = self._call("rook_evaluate", **args)
        return res["page"]["result"]

    def click(self, ref: str) -> dict[str, Any]:
        return self._call("rook_click", ref=ref)

    def hover(self, ref: str) -> dict[str, Any]:
        return self._call("rook_hover", ref=ref)

    def fill(self, ref: str, value: str) -> dict[str, Any]:
        return self._call("rook_fill", ref=ref, value=value)

    def select_option(
        self,
        ref: str,
        *,
        value: str | None = None,
        label: str | None = None,
        index: int | None = None,
    ) -> dict[str, Any]:
        return self._call("rook_select_option", ref=ref, value=value, label=label, index=index)

    def focus(self, ref: str) -> dict[str, Any]:
        return self._call("rook_focus", ref=ref)

    def type_text(self, ref: str, text: str) -> dict[str, Any]:
        return self._call("rook_type_text", ref=ref, text=text)

    def press_key(
        self,
        key: str,
        *,
        ref: str | None = None,
        modifiers: list[str] | None = None,
    ) -> dict[str, Any]:
        return self._call("rook_press_key", key=key, ref=ref, modifiers=modifiers)

    def scroll(
        self,
        x: float,
        y: float,
        *,
        ref: str | None = None,
        relative: bool = False,
    ) -> dict[str, Any]:
        return self._call("rook_scroll", x=x, y=y, ref=ref, relative=relative)

    def extract(self, selector: str) -> list[str]:
        res = self._call("rook_extract", selector=selector)
        return json.loads(res["page"]["result"])

    def wait_for(
        self,
        *,
        selector: str | None = None,
        text: str | None = None,
        text_gone: str | None = None,
        network_idle: bool = False,
        timeout_ms: int = 1000,
    ) -> bool:
        args: dict[str, Any] = {"timeout_ms": timeout_ms}
        if selector is not None:
            args["selector"] = selector
        if text is not None:
            args["text"] = text
        if text_gone is not None:
            args["text_gone"] = text_gone
        if network_idle:
            args["network_idle"] = True
        res = self._call("rook_wait", **args)
        return bool(res.get("condition_met", False))

    def console_logs(self, *, clear: bool = False) -> list[str]:
        res = self._call("rook_console_logs", clear=clear)
        return list(res.get("lines", []))

    def network_log(self, *, clear: bool = False) -> list[dict[str, Any]]:
        res = self._call("rook_network_log", clear=clear)
        return list(res.get("entries", []))

    def set_request_policy(
        self,
        *,
        block_resource_types: list[str] | None = None,
        block_url_patterns: list[str] | None = None,
    ) -> dict[str, Any]:
        return self._call(
            "rook_set_request_policy",
            block_resource_types=block_resource_types or [],
            block_url_patterns=block_url_patterns or [],
        )["policy"]

    def screenshot(self, path: str | Path | None = None) -> bytes:
        res = self._call("rook_render_png")
        meta = json.loads(res["page"]["result"])
        frame = meta["frame"]
        total = int(meta["bytes"])
        chunk_size = int(meta.get("chunk_bytes", 32768))
        out = bytearray()
        offset = 0
        while offset < total:
            length = min(chunk_size, total - offset)
            chunk_res = self._call("rook_read_png", frame=frame, offset=offset, length=length)
            chunk = json.loads(chunk_res["page"]["result"])
            out.extend(base64.b64decode(chunk["data"]))
            offset += length
        data = bytes(out)
        if path is not None:
            Path(path).write_bytes(data)
        return data

    def svg(self, path: str | Path | None = None) -> bytes:
        res = self._call("rook_render_svg")
        env = json.loads(res["page"]["result"])
        data = gzip.decompress(base64.b64decode(env["data"]))
        if path is not None:
            Path(path).write_bytes(data)
        return data

    def pdf(self, path: str | Path | None = None) -> bytes:
        res = self._call("rook_render_pdf")
        env = json.loads(res["page"]["result"])
        data = base64.b64decode(env["data"])
        if path is not None:
            Path(path).write_bytes(data)
        return data

    @staticmethod
    def find_ref(
        tree: dict[str, Any],
        *,
        id: str | None = None,
        role: str | None = None,
        name: str | None = None,
        text: str | None = None,
    ) -> str:
        """Find a live `ref` from either a `snapshot()` response or an `a11y()` report."""
        nodes = tree.get("nodes") if "nodes" in tree else tree.get("page", {}).get("snapshot", {}).get("nodes", [])
        for node in nodes:
            attrs = node.get("attributes", {})
            if id is not None and attrs.get("id") != id:
                continue
            if role is not None and node.get("role") != role:
                continue
            if name is not None and name not in str(node.get("name", "")):
                continue
            if text is not None and text not in str(node.get("text", "")):
                continue
            return str(node["ref"])
        raise RookError("no matching ref found in snapshot/a11y tree")
