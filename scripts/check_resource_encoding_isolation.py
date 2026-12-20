#!/usr/bin/env python3
"""Actual MCP resource charset preparation, stale CSS, quotas and policy probes."""
import sys
sys.dont_write_bytecode=True
import base64,datetime,hashlib,json,threading,urllib.parse
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from mcp_client import McpClient,McpToolError
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/resource-encoding-isolation.json');rows=[];hits=[];script_seen=threading.Event();release_script=threading.Event();style_seen=threading.Event();release_style=threading.Event();style_second=threading.Event();counts={}
    legacy=b'globalThis.answer="\xe6";';raw_sri='sha256-'+base64.b64encode(hashlib.sha256(legacy).digest()).decode();normalized_sri='sha256-'+base64.b64encode(hashlib.sha256(legacy.decode('cp1251').encode()).digest()).decode()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            path=urllib.parse.urlsplit(self.path).path;hits.append(self.path);counts[path]=counts.get(path,0)+1;mime='text/javascript';body=legacy;headers={}
            if path.startswith('/doc'):
                mime='text/html;charset='+('windows-1251' if path=='/doc1251' else 'windows-1252' if path=='/doc1252' else 'utf-8');body=b'<!doctype html><p id=p>Healthy</p><button id=go>Go</button>'
                if path=='/doc-csp':headers['Content-Security-Policy']="script-src 'none'"
            elif path=='/held.js':script_seen.set();release_script.wait(3)
            elif path=='/swap.css':
                mime='text/css'
                if counts[path]==1:style_seen.set();release_style.wait(3);body=b'@import "/ghost.css";#p{--marker:"\xe6"}'
                else:style_second.set();body=b'#p{--marker:"\xe6"}'
            elif path=='/ghost.css':mime='text/css';body=b'#p{--marker:"ghost"}'
            elif path in ['/plain.js','/wrong.css']:mime='text/plain;charset=windows-1251'
            elif path=='/header.js':mime='text/javascript;charset=windows-1252'
            elif path=='/utf8-quote.js':mime='text/javascript;charset=utf-8';body=b'globalThis.answer="\xc3\x22;globalThis.after=1;'
            elif path=='/module.js':mime='text/javascript;charset=windows-1251';body=b'globalThis.answer="\xe9";'
            elif path=='/over.js':body=b'x'*(2*1024*1024+1)
            elif path=='/expand.js':mime='text/javascript;charset=windows-1252';body=b'//'+b'\x80'*800000+b'\n globalThis.answer="must not run";'
            elif path=='/over.css':mime='text/css';body=b'x'*(65536+1)
            elif path=='/expand.css':mime='text/css;charset=windows-1252';body=b'#p{--marker:"'+b'\x80'*30000+b'"}'
            self.send_response(200);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(body)))
            for key,value in headers.items():self.send_header(key,value)
            self.end_headers()
            try:self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);paths=[Path(__file__),R/'scripts/mcp_client.py',binary,binary.parent/'rook-worker'];pins=lambda:{str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    def tool(name,**kw):return json.loads(client.tool('rook_'+name,kw))
    def ev(source,s=None):return tool('evaluate',session=s or sid,source=source)['page']['result']
    def check(name,actual,expected=True):
        row=dict(name=name,actual=actual,expected=expected,correct=actual==expected);rows.append(row);print(name,row['correct'],flush=True);require(row['correct'],row)
    def nav(path='/doc1251',s=None):return tool('navigate',session=s or sid,url=origin+path)
    def wait(s=None):require(tool('wait',session=s or sid,selector='[data-ready]',timeout_ms=2000)['condition_met'],'Resource callback deadline')
    def script(path,charset=None,integrity=None,module=False,s=None,poison=False):
        source='delete globalThis.answer;globalThis.events=[];document.documentElement.removeAttribute("data-ready");globalThis.asset=document.createElement("script");'
        for key,value in [('charset',charset),('integrity',integrity),('type','module' if module else None),('src',path)]:
            if value is not None:source+='asset.setAttribute('+json.dumps(key)+','+json.dumps(value)+');'
        if poison:source+='Object.defineProperty(asset,"charset",{get(){return "UTF-8"}});Object.defineProperty(asset,"src",{get(){return "http://169.254.169.254/"}});asset.getAttribute=()=>"UTF-8";Object.defineProperty(document,"characterSet",{get(){return "UTF-8"}});'
        source+='asset.onload=()=>{events.push("load");document.documentElement.setAttribute("data-ready","")};asset.onerror=()=>{events.push("error");document.documentElement.setAttribute("data-ready","")};document.body.append(asset)';ev(source,s)
    def sheet(path,charset=None):
        source='document.documentElement.removeAttribute("data-ready");globalThis.events=[];globalThis.sheet=document.createElement("link");sheet.setAttribute("rel","stylesheet");sheet.setAttribute("href",'+json.dumps(path)+');'
        if charset is not None:source+='sheet.charset='+json.dumps(charset)+';'
        source+='sheet.onload=()=>{events.push("load");document.documentElement.setAttribute("data-ready","")};sheet.onerror=()=>{events.push("error");document.documentElement.setAttribute("data-ready","")};document.body.append(sheet)';ev(source)
    try:
        client.initialize();sid=tool('session_create')['session'];other=tool('session_create')['session'];nav()
        check('typed-native-charset-interfaces',ev('JSON.stringify((()=>{const s=document.createElement("script"),l=document.createElement("link");s.charset=null;l.charset="windows-1251";return [s.charset,l.charset,l instanceof HTMLLinkElement,Object.prototype.toString.call(l),Object.getOwnPropertyDescriptor(HTMLLinkElement.prototype,"charset").enumerable]})())'),'["null","windows-1251",true,"[object HTMLLinkElement]",true]')
        check('charset-getter-setter-brands',ev('JSON.stringify((()=>{const a=[];for(const C of [HTMLScriptElement,HTMLLinkElement]){const d=Object.getOwnPropertyDescriptor(C.prototype,"charset");for(const f of [()=>d.get.call(document.body),()=>d.set.call({},"UTF-8")])try{f();a.push("accepted")}catch(e){a.push(e.name)}}return a})())'),'["TypeError","TypeError","TypeError","TypeError"]')
        script('/legacy.js',poison=True);wait();check('page-getters-cannot-select-native-resource-encoding-or-URL',ev('JSON.stringify([answer,events])'),'["ж",["load"]]');check('poisoned-src-did-not-select-private-URL',hits[-1],'/legacy.js')
        nav();script('/held.js',charset='windows-1251');require(script_seen.wait(1),'Held script was not requested');ev('asset.charset="windows-1252"');release_script.set();wait();check('classic-fallback-is-captured-before-request-completion',ev('JSON.stringify([answer,asset.charset,events])'),'["ж","windows-1252",["load"]]');check('charset-change-does-not-restart-started-script',counts['/held.js'],1)
        nav();script('/header.js',charset='windows-1251');wait();check('HTTP-charset-overrides-prepared-fallback',ev('answer'),'æ')
        nav();script('/legacy.js',charset='unknown');wait();check('unknown-element-charset-uses-native-document-fallback',ev('answer'),'ж')
        nav('/doc1252',other);script('/legacy.js',s=other);wait(other);check('fallback-isolated-in-second-session',ev('answer',other),'æ');check('second-session-does-not-change-first',ev('answer'),'ж')
        nav('/doc');script('/utf8-quote.js');wait();check('malformed-sequence-preserves-JS-string-delimiter',ev('JSON.stringify([answer,after,events])'),'["�",1,["load"]]')
        nav();script('/module.js',charset='windows-1251',module=True);wait();check('module-ignores-document-element-and-HTTP-legacy-encoding',ev('JSON.stringify([answer,events])'),'["�",["load"]]')
        for label,sri,expected in [('raw',raw_sri,'["ж",["load"]]'),('normalized',normalized_sri,'[null,["error"]]')]:
            nav();script('/legacy.js',charset='windows-1251',integrity=sri);wait();check('integrity-'+label+'-before-character-decode',ev('JSON.stringify([globalThis.answer??null,events])'),expected)
        for path in ['/over.js','/expand.js','/plain.js']:
            nav('/doc');script(path);wait();check(path+'-cannot-execute',ev('JSON.stringify([typeof answer,events])'),'["undefined",["error"]]');check(path+'-realm-remains-healthy',ev('21*2'),'42')
        for path in ['/over.css','/expand.css','/wrong.css']:
            nav('/doc');ev('const base=document.createElement("style");base.textContent=\'#p{--marker:"base"}\';document.head.append(base)');sheet(path);wait();check(path+'-retains-unrelated-sheet',ev('JSON.stringify([getComputedStyle(document.getElementById("p")).getPropertyValue("--marker"),events])'),'["\\"base\\"",["error"]]');check(path+'-realm-remains-healthy',ev('21*2'),'42')
        nav('/doc');sheet('/swap.css','windows-1251');require(style_seen.wait(1),'Old style was not requested');ev('sheet.charset="windows-1252"');require(style_second.wait(1),'Charset change did not prepare new sheet');wait();check('new-charset-sheet-applies-native-decoded-value',ev('JSON.stringify([getComputedStyle(document.getElementById("p")).getPropertyValue("--marker"),events])'),'["\\"æ\\"",["load"]]');release_style.set();tool('wait',session=sid,selector='#never-matches',timeout_ms=100);check('late-retired-sheet-does-not-resurrect-or-refire',ev('JSON.stringify([getComputedStyle(document.getElementById("p")).getPropertyValue("--marker"),events])'),'["\\"æ\\"",["load"]]');check('late-retired-sheet-cannot-start-imports','/ghost.css' not in hits)
        nav('/doc');start=len(hits);ev('const d=document.createElement("div");d.innerHTML=\'<script src="/inert.js" charset="windows-1251"><\\/script>\';document.body.append(d)');tool('wait',session=sid,selector='#never',timeout_ms=50);check('fragment-script-charset-does-not-grant-resource-IO',len(hits),start)
        nav('/doc-csp');start=len(hits);script('/csp.js',charset='windows-1251');tool('wait',session=sid,selector='#never',timeout_ms=50);check('charset-does-not-bypass-CSP-no-IO',len(hits),start)
        nav('/doc');script('http://169.254.169.254/latest/meta-data/',charset='windows-1251');wait();check('legacy-charset-does-not-bypass-SSRF',ev('JSON.stringify([typeof answer,events])'),'["undefined",["error"]]');check('no-public-native-decoder-or-request-handle',ev('JSON.stringify([typeof __rook_resource_encoding,typeof __rook_resource_request])'),'["undefined","undefined"]');nav();check('fresh-document-after-resource-errors-recovers',ev('21*2'),'42');tool('session_close',session=sid);tool('session_close',session=other)
    finally:release_script.set();release_style.set();client.close();server.shutdown();server.server_close();thread.join()
    require(before==pins(),'Resource encoding authority inputs changed');output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Actual native MCP preparation capture, typed charset brands, private state vs page getters, session separation, SRI raw bytes, malformed delimiters, encoded/decoded resource caps and MIME, pending stylesheet replacement/no late imports, inert script/CSP/SSRF and recovery. No hard native CPU/RSS, complete CSS/HTML/WPT or production-security proof.',input_sha256=before,inputs_unchanged=True,requests=hits,results=rows),ensure_ascii=False,indent=2)+'\n');print({'checks':len(rows)},flush=True)
if __name__=='__main__':main()
