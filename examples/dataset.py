#!/usr/bin/env python3
"""Native AI click consumes live dataset attributes, stdlib only."""
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from mcp_client import McpClient

binary = Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()
c = McpClient([str(binary),'mcp'])
try:
    c.initialize()
    tool = lambda name,**kw: json.loads(c.tool('rook_'+name,kw))
    sid = tool('session_create')['session']
    page = tool('load',session=sid,html='''<!doctype html><html data-greeting="Hello Rook">
<button id=go>Go</button><p id=out>Waiting</p><script>document.getElementById('go').onclick=()=>{
const n=document.getElementById('out');n.dataset.state='done';n.textContent=document.documentElement.dataset.greeting;};</script>''')
    ref = next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go')
    tool('click',session=sid,ref=ref)
    result = json.loads(tool('extract',session=sid,selector='#out[data-state=done]')['page']['result'])
    if result!=['Hello Rook']:
        raise RuntimeError(result)
    tool('session_close',session=sid)
finally:
    c.close()
print('Hello Rook')
