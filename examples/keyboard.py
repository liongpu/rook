#!/usr/bin/env python3
"""Native MCP fill/focus/Enter/timer/extract; stdlib client, no model required."""
import json
from pathlib import Path
import sys
sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'scripts'))
from mcp_client import McpClient

binary = Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve()
client = McpClient([str(binary), 'mcp'])
def tool(name, **params): return json.loads(client.tool('rook_'+name, params))
def ref(page, name): return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==name)
try:
    client.initialize()
    session = tool('session_create')['session']
    page = tool('load', session=session, html='''<input id=name><p id=out>Waiting</p>
<script>document.getElementById('name').onkeydown=e=>{if(e.key==='Enter'){
e.preventDefault();setTimeout(()=>{const p=document.getElementById('out');
p.textContent='Hello '+document.getElementById('name').value;
p.setAttribute('data-done','1')},20)}};</script>''')
    page = tool('fill', session=session, ref=ref(page,'name'), value='Rook')
    page = tool('focus', session=session, ref=ref(page,'name'))
    tool('press_key', session=session, ref=ref(page,'name'), key='Enter')
    ready = tool('wait', session=session, selector='[data-done]', timeout_ms=1000)
    if not ready['condition_met']: raise RuntimeError('Keyboard workflow timed out')
    result = tool('extract', session=session, selector='#out')
    print(json.loads(result['page']['result'])[0])
    tool('session_close', session=session)
finally: client.close()
