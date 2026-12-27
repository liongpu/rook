#!/usr/bin/env python3
"""Packaged exact arena boundary, high-ID AI fill and native data view."""
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient

limit = json.loads((ROOT/'benchmarks/dom-capacity.json').read_text())['node_limit']
binary = Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()
c = McpClient([str(binary),'mcp'])
try:
    c.initialize()
    tool = lambda name,**kw: json.loads(c.tool('rook_'+name,kw))
    sid = tool('session_create')['session']
    html = '<!doctype html>'+'<i></i>'*(limit-6)+'<input id=tail>'
    page = tool('load',session=sid,html=html)
    tail = next(n for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='tail')
    if tail['id']!=limit-1:
        raise RuntimeError('Highest arena ID did not match')
    tool('fill',session=sid,ref=tail['ref'],value='Hello Rook')
    source = 'JSON.stringify((()=>{const n=document.getElementById("tail");n.dataset.marker="native";return [n.value,n.dataset.marker,document.querySelectorAll("*").length];})())'
    value = json.loads(tool('evaluate',session=sid,source=source)['page']['result'])
    if value!=['Hello Rook','native',limit-2]:
        raise RuntimeError(value)
    tool('session_close',session=sid)
finally:
    c.close()
print('Hello Rook')
