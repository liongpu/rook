#!/usr/bin/env python3
"""Native MCP selection, typing and change-on-blur; standard library only."""
import json
from pathlib import Path
import sys
sys.dont_write_bytecode=True
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts'))
from mcp_client import McpClient
binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve()
c=McpClient([str(binary),'mcp'])
def tool(name,**params):return json.loads(c.tool('rook_'+name,params))
def ref(page,name):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
try:
    c.initialize();s=tool('session_create')['session']
    page=tool('load',session=s,html='''<input id=name value=initial><button id=next type=button>Next</button><p id=out>Waiting</p>
<script>document.getElementById('name').onchange=()=>{const p=document.getElementById('out');p.textContent='Hello '+document.getElementById('name').value;p.setAttribute('data-done','1')};</script>''')
    page=tool('select_text',session=s,ref=ref(page,'name'),start=0,end=7)
    page=tool('type_text',session=s,ref=ref(page,'name'),text='Rook')
    tool('focus',session=s,ref=ref(page,'next'))
    if not tool('wait',session=s,selector='[data-done]',timeout_ms=1000)['condition_met']:raise RuntimeError('Editing workflow timed out')
    result=tool('extract',session=s,selector='#out');print(json.loads(result['page']['result'])[0])
    tool('session_close',session=s)
finally:c.close()
