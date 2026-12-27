#!/usr/bin/env python3
"""Actual MCP document charset authority, byte bounds, navigation and recovery."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading,urllib.parse
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/encoding-isolation.json');rows=[];hits=[]
    capacity_manifest=R/'benchmarks/dom-capacity.json'
    document_limit=json.loads(capacity_manifest.read_text())['body_bytes']
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_POST(self):self.do_GET()
        def do_GET(self):
            p=urllib.parse.urlsplit(self.path);raw=self.rfile.read(int(self.headers.get('Content-Length','0')));hits.append(dict(path=self.path,method=self.command,body_hex=raw.hex()));mime='text/html;charset=windows-1252';status=200;location=None
            if p.path=='/cp1251':mime='text/html;charset=windows-1251';body=b'<p id=p>\xe6</p>'
            elif p.path=='/legacy':body=b'<!doctype html><form id=f method=post action=/sink enctype=text/plain><input type=hidden name=_charset_><input id=q name=p><button id=go>Go</button></form>'
            elif p.path=='/links':body=b'<!doctype html><base href="/base?p=\xe9"><a id=a href="/sink?p=\xe9">Go</a>'
            elif p.path=='/inert':body=b'<!doctype html><!--<img src=/private><script src=/private></script>--><p id=p>\xe9</p>'
            elif p.path=='/malformed':mime='text/html;charset=utf-8';body=b'<!doctype html><p id=p>\xc3"X\xff</p>'
            elif p.path=='/expand':body=b'\x80'*(document_limit//3+1)
            elif p.path=='/encoded-limit':body=b'A'*(document_limit+1)
            elif p.path in ['/redirect307','/redirect303']:status=int(p.path[-3:]);location='/sink';body=b''
            else:mime='text/html;charset=utf-8';body=b'<!doctype html><p id=done>OK</p>'
            self.send_response(status);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)))
            if location:self.send_header('Location',location)
            self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',capacity_manifest,binary,binary.parent/'rook-worker'];pins=lambda:{str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def ev(source,s=None):return tool('evaluate',session=s or sid,source=source)['page']['result']
    def check(name,actual,expected=True):
        row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);require(row['correct'],row)
    def reject(name,fragment,fn):
        try:fn();actual='accepted'
        except McpToolError as error:actual=str(error)
        check(name,fragment in actual)
    def nav(path,s=None):return tool('navigate',session=s or sid,url=origin+path)
    def ref(page,id):return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id')==id)
    try:
        client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];nav('/cp1251');check('native-canonical-readonly-aliases',ev('JSON.stringify([document.characterSet,document.charset,document.inputEncoding])'),'["windows-1251","windows-1251","windows-1251"]')
        check('charset-setter-and-brand',ev('JSON.stringify((()=>{const d=Object.getOwnPropertyDescriptor(Document.prototype,"characterSet"),a=[];try{(()=>{"use strict";document.characterSet="UTF-8"})()}catch(e){a.push(e.name)}try{d.get.call(document.body)}catch(e){a.push(e.name)}return a})())'),'["TypeError","TypeError"]')
        ev('document.head.insertAdjacentHTML("beforeend",\'<meta charset=utf-8>\');document.body.insertAdjacentHTML("beforeend",\'<meta charset=windows-1252>\')');check('character-fragments-do-not-redecode-live-document',ev('JSON.stringify([document.characterSet,document.getElementById("p").textContent])'),'["windows-1251","ж"]')
        nav('/healthy',other);check('document-encoding-isolated-between-sessions',ev('document.characterSet',other),'UTF-8');check('other-session-does-not-change-first',ev('document.characterSet'),'windows-1251')
        tool('load',session=sid,url=origin+'/',html='<p id=p>Việt</p>');check('trusted-character-load-is-UTF8-fresh-metadata',ev('JSON.stringify([document.characterSet,document.getElementById("p").textContent])'),'["UTF-8","Việt"]')
        check('no-public-native-decoder-selection-handle',ev('JSON.stringify([typeof __rook_decoder,typeof __rook_document_encoding,typeof __rook_op])'),'["undefined","undefined","undefined"]')
        nav('/links');check('HTML-href-query-uses-document-encoding',ev('document.getElementById("a").href'),origin+'/sink?p=%E9');check('base-href-query-uses-document-encoding',ev('document.baseURI'),origin+'/base?p=%E9')
        ev('fetch("/sink?fetch=é").then(()=>{const p=document.createElement("p");p.id="fetched";document.body.append(p)})');require(tool("wait",session=sid,selector="#fetched",timeout_ms=1000)["condition_met"],"Fetch did not finish");check('Fetch-URL-keeps-UTF8-query',hits[-1]['path'],'/sink?fetch=%C3%A9')
        nav('/inert');check('encoded-comment-markup-grants-no-resource-IO',not any('/private' in h['path'] for h in hits));check('legacy-inert-page-text-is-decoded',ev('document.getElementById("p").textContent'),'é')
        nav('/malformed');check('malformed-UTF8-keeps-delimiting-quote',ev('document.getElementById("p").textContent'),'�"X�')
        for path,fragment in [('/expand','decoded document limit'),('/encoded-limit','document body limit')]:
            reject(path+'-quota',fragment,lambda:nav(path));reject(path+'-failed-realm-revoked','before page actions',lambda:tool('snapshot',session=sid));nav('/healthy');check(path+'-fresh-document-recovers',ev('21*2'),'42')
        page=nav('/legacy');old=ref(page,'go');tool('fill',session=sid,ref=ref(page,'q'),value='é 😀');page=tool('snapshot',session=sid);reject('fill-invalidates-prior-ref','stale',lambda:tool('click',session=sid,ref=old));tool('click',session=sid,ref=ref(page,'go'));check('AI-fill-click-sends-actual-legacy-bytes',hits[-1]['body_hex'],b'_charset_=windows-1252\r\np=\xe9 &#128512;\r\n'.hex());check('form-result-has-fresh-response-charset',ev('document.characterSet'),'UTF-8')
        for status in [307,303]:
            nav('/legacy');ev('document.getElementById("q").value="é";document.getElementById("f").action="/redirect'+str(status)+'";document.getElementById("f").submit()');sink=hits[-1];check('redirect-'+str(status)+'-method',sink['method'],'POST' if status==307 else 'GET');check('redirect-'+str(status)+'-legacy-body',sink['body_hex'],b'_charset_=windows-1252\r\np=\xe9\r\n'.hex() if status==307 else '')
        nav('/legacy');ev('document.getElementById("f").action="http://169.254.169.254/latest/meta-data/"');reject('charset-does-not-grant-SSRF-authority','non-public address',lambda:ev('document.getElementById("f").submit()'));nav('/healthy');check('SSRF-failure-fresh-document-recovers',ev('21*2'),'42');tool('session_close',session=sid);tool('session_close',session=other)
    finally:client.close();server.shutdown();server.server_close();thread.join()
    require(before==pins(),'Encoding authority input drift');output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual native MCP readonly charset identity, trusted character vs byte input, fragment/session isolation, HTML URL vs Fetch encoding, encoded/decoded byte caps, stale refs, AI legacy scalar POST, byte redirects, SSRF and recovery. Accounting/deadline bounds and deterministic native smoke are not hard process CPU/RSS caps, sustained fuzz or an independent audit.',input_sha256=before,inputs_unchanged=True,requests=hits,results=rows),ensure_ascii=False,indent=2)+'\n');print({'checks':len(rows)},flush=True)
if __name__=='__main__':main()
