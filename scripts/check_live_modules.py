#!/usr/bin/env python3
"""Opt-in public HTTPS import-map/JSON/SRI smoke, no mutation/perf claim."""
import base64,datetime,hashlib,json,subprocess,sys
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
ROOT=Path(__file__).resolve().parents[1]
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else ROOT/'artifacts/rook').resolve();url='https://esm.sh/htm@3.1.1'
    raw=subprocess.check_output(['curl','--fail','--location','--silent','--show-error','--max-time','25',url],timeout=30)
    if len(raw)>65536:raise RuntimeError('live module entry bound')
    integrity='sha256-'+base64.b64encode(hashlib.sha256(raw).digest()).decode()
    json_url='https://cdn.jsdelivr.net/npm/htm@3.1.1/package.json'
    json_raw=subprocess.check_output(['curl','--fail','--location','--silent','--show-error','--max-time','25',json_url],timeout=30)
    if len(json_raw)>65536:raise RuntimeError('live JSON module bound')
    json_integrity='sha256-'+base64.b64encode(hashlib.sha256(json_raw).digest()).decode()
    paths=[Path(__file__),ROOT/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];before={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'public GET-only HTTPS import-map/JSON external module graph smoke, not a real-site performance/full compatibility benchmark; root library bytes enforced by SRI, CDN descendants not integrity pinned','module':url,'root_integrity':integrity,'json_module':json_url,'json_integrity':json_integrity,'input_sha256':before}
    c=McpClient([str(binary),'mcp'])
    def tool(name,**p):return json.loads(c.tool('rook_'+name,p))
    try:
        c.initialize();s=tool('session_create')['session']
        mapping={'imports':{'htm':url,'package':json_url},'integrity':{url:integrity,json_url:json_integrity}}
        html='<p id=out>Waiting</p><script type=importmap>'+json.dumps(mapping)+'</script><script type=module>import htm from "htm";import pkg from "package" with {type:"json"};const html=htm.bind((tag,props,...children)=>({tag,props,children}));const node=html`<h1 title="Rook">Hello ${"web"}</h1>`;globalThis.liveModule={tag:node.tag,title:node.props.title,text:node.children.join(""),library:typeof htm,package:pkg.name,version:pkg.version};const out=document.getElementById("out");out.textContent=liveModule.text;out.setAttribute("data-ready","1");</script>'
        response=tool('load',session=s,url='https://example.com/',html=html);report['warnings']=response['page']['warnings']
        if not tool('wait',session=s,selector='[data-ready]',timeout_ms=1500)['condition_met']:raise RuntimeError('public module did not settle')
        actual=json.loads(tool('evaluate',session=s,source='JSON.stringify(liveModule)')['page']['result']);report['actual']=actual;report['ok']=actual=={'tag':'h1','title':'Rook','text':'Hello web','library':'function','package':'htm','version':'3.1.1'}
        if not report['ok']:raise RuntimeError('public module output mismatch')
        tool('session_close',session=s)
    except Exception as e:report['ok']=False;report['error']=str(e)
    finally:c.close()
    report['inputs_unchanged']=before=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};assert report['inputs_unchanged']
    (ROOT/'reports/latest/live-modules.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
    if not report['ok']:raise SystemExit(1)
if __name__=='__main__':main()
