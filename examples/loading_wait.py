#!/usr/bin/env python3
"""Read through a stylesheet slower than one finite document wait, stdlib only."""
import json
from pathlib import Path
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path == '/slow.css':
            time.sleep(2.15)
            body, mime = b'#out{color:rgb(1,2,3)}', 'text/css'
        else:
            body = b'<!doctype html><link rel=stylesheet href=/slow.css><script>globalThis.runs=1;</script><p id=out>Hello Rook</p>'
            mime = 'text/html'
        self.send_response(200)
        self.send_header('Content-Type', mime)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
thread = threading.Thread(target=server.serve_forever)
thread.start()
origin = 'http://127.0.0.1:'+str(server.server_port)
binary = Path(sys.argv[1] if len(sys.argv) > 1 else 'artifacts/rook').resolve()
client = McpClient([str(binary), 'mcp', '--allow-loopback-origin', origin])
try:
    client.initialize()
    tool = lambda name, **kw: json.loads(client.tool('rook_'+name, kw))
    sid = tool('session_create')['session']
    page = tool('navigate', session=sid, url=origin+'/')['page']
    if not page['document_complete'] or not page['realm_valid']:
        raise RuntimeError('Delayed stylesheet document did not complete')
    actual = tool('evaluate', session=sid, source='JSON.stringify([runs,getComputedStyle(document.getElementById("out")).color,document.getElementById("out").textContent])')['page']['result']
    if json.loads(actual) != [1, 'rgb(1, 2, 3)', 'Hello Rook']:
        raise RuntimeError(actual)
    tool('session_close', session=sid)
finally:
    try:
        client.close()
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
print('Hello Rook')
