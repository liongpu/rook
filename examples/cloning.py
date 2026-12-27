#!/usr/bin/env python3
"""Native cloned form controls receive real AI fill/click, stdlib only."""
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
    tool('load',session=sid,html='<!doctype html><main id=root><input id=value><button id=go>Copy</button><p id=out>Waiting</p></main>')
    tool('evaluate',session=sid,source="const n=document.getElementById('root').cloneNode(true);n.id='copy';n.querySelector('#value').id='copy-value';n.querySelector('#go').id='copy-go';n.querySelector('#out').id='copy-out';n.querySelector('#copy-go').onclick=()=>n.querySelector('#copy-out').textContent=n.querySelector('#copy-value').value;document.body.append(n)")
    def ref(id):
        page=tool('snapshot',session=sid)
        return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
    tool('fill',session=sid,ref=ref('copy-value'),value='Hello Rook')
    tool('click',session=sid,ref=ref('copy-go'))
    result=json.loads(tool('extract',session=sid,selector='#copy-out')['page']['result'])
    if result!=['Hello Rook']:
        raise RuntimeError(result)
    tool('session_close',session=sid)
finally:
    c.close()
print('Hello Rook')
