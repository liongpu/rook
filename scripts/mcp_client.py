#!/usr/bin/env python3
"""Owned bounded synchronous MCP stdio client for checks/measurements."""
import hashlib
import json
import os
import queue
import signal
import subprocess
import threading
import time

MAX_FRAME = 512 * 1024


class McpProtocolError(RuntimeError): pass
class McpToolError(RuntimeError): pass


class McpClient:
    def __init__(self, command, *, pass_fds=()):
        self.command = command
        self.proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, start_new_session=True, pass_fds=pass_fds)
        self.responses = queue.Queue(maxsize=32)
        self.stderr_tail = bytearray()
        self.seq = 0
        self.metrics = []
        self.readers = [threading.Thread(target=self._read, daemon=True),
                        threading.Thread(target=self._stderr, daemon=True)]
        for reader in self.readers:
            reader.start()

    def _read(self):
        try:
            while True:
                line = self.proc.stdout.readline(MAX_FRAME + 1)
                if not line:
                    raise RuntimeError('MCP stdout closed')
                if len(line) > MAX_FRAME or not line.endswith(b'\n'):
                    raise RuntimeError('MCP output frame limit/framing error')
                value = json.loads(line)
                self.responses.put_nowait((value, line))
        except Exception as error:
            try:
                self.responses.put_nowait(error)
            except queue.Full:
                pass

    def _stderr(self):
        while True:
            data = self.proc.stderr.read(4096)
            if not data:
                return
            self.stderr_tail.extend(data)
            if len(self.stderr_tail) > 8192:
                del self.stderr_tail[:-8192]

    def send(self, value):
        frame = (json.dumps(value, ensure_ascii=True, separators=(',', ':')) + '\n').encode()
        if len(frame) > MAX_FRAME:
            raise ValueError('MCP client request frame limit exceeded')
        self.proc.stdin.write(frame)
        self.proc.stdin.flush()
        return len(frame)

    def call(self, method, params=None, timeout=15):
        self.seq += 1
        start = time.perf_counter_ns()
        sent = self.send({'jsonrpc': '2.0', 'id': self.seq, 'method': method, 'params': params or {}})
        try:
            reply = self.responses.get(timeout=timeout)
        except queue.Empty as error:
            raise TimeoutError('MCP request timed out: ' + method) from error
        if isinstance(reply, Exception):
            raise reply
        value, frame = reply
        if value.get('jsonrpc') != '2.0' or value.get('id') != self.seq:
            raise RuntimeError('MCP response ID/protocol mismatch: ' + repr(value))
        self.metrics.append({'method': method, 'tool': (params or {}).get('name'),
                             'elapsed_ms': (time.perf_counter_ns() - start) / 1e6,
                             'request_bytes': sent, 'response_bytes': len(frame),
                             'response_sha256': hashlib.sha256(frame).hexdigest()})
        return value

    def initialize(self):
        reply = self.call('initialize', {'protocolVersion': '2024-11-05', 'capabilities': {},
                                        'clientInfo': {'name': 'Rook benchmark/check client', 'version': '1'}})
        if 'error' in reply or reply['result']['protocolVersion'] != '2024-11-05':
            raise RuntimeError('Unsupported MCP initialize reply: ' + repr(reply))
        self.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
        tools = self.call('tools/list')
        if 'error' in tools:
            raise RuntimeError('MCP tools/list failed: ' + repr(tools))
        return {'initialize': reply['result'], 'tools': tools['result']['tools']}

    def tool(self, name, arguments=None, *, timeout=15):
        reply = self.call('tools/call', {'name': name, 'arguments': arguments or {}}, timeout=timeout)
        if 'error' in reply:
            raise McpProtocolError('MCP protocol error: ' + json.dumps(reply['error']))
        result = reply['result']
        if result.get('isError'):
            raise McpToolError('MCP tool error: ' + json.dumps(result))
        content = result.get('content', [])
        if not content or any(x.get('type') != 'text' for x in content):
            raise RuntimeError('Expected MCP text content: ' + repr(result))
        return '\n'.join(x['text'] for x in content)

    def close(self, strict=True):
        try:
            if self.proc.poll() is None:
                self.proc.stdin.close()
                self.proc.wait(timeout=5)
            if strict and self.proc.returncode != 0:
                raise RuntimeError('MCP server exited with ' + str(self.proc.returncode) + ': ' + self.stderr_tail.decode(errors='replace'))
        finally:
            # A private process group contains only this owned server and helpers.
            try:
                os.killpg(self.proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            self.proc.wait()
            for reader in self.readers:
                reader.join(timeout=2)

    def abort(self):
        try:
            os.killpg(self.proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        self.proc.wait(timeout=5)
        for reader in self.readers:
            reader.join(timeout=2)
