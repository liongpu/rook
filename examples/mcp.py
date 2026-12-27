#!/usr/bin/env python3
"""Native local MCP example; Python standard library only."""
import json
from pathlib import Path
import sys
sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient

binary = Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve()
client = McpClient([str(binary),'mcp'])
def tool(name, **params): return json.loads(client.tool('rook_'+name,params))
def ref(result,id): return next(n['ref'] for n in result['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
try:
    client.initialize()
    session = tool('session_create')['session']
    page = tool('load',session=session,html='<input id=name><button id=go onclick="document.getElementById(\'out\').textContent=\'Hello \'+document.getElementById(\'name\').value">Go</button><p id=out>Waiting</p>')
    page = tool('fill',session=session,ref=ref(page,'name'),value='Rook')
    tool('click',session=session,ref=ref(page,'go'))
    result = tool('extract',session=session,selector='#out')
    print(json.loads(result['page']['result'])[0])
    tool('session_close',session=session)
finally: client.close()
