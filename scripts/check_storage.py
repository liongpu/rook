#!/usr/bin/env python3
"""Owned HTTP Web Storage contracts in actual Rook and disposable Chrome."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,threading,time
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from chrome_pipe import ChromePipe,CHROME
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
def cases():
 out=[]
 def add(name,source,expected,chrome=None,note=None):
  row=dict(name=name,source=source,expected=expected)
  if chrome is not None:row.update(expected_chrome=chrome,reference_note=note)
  out.append(row)
 add('shape','return [localStorage===localStorage,sessionStorage===sessionStorage,localStorage!==sessionStorage,localStorage instanceof Storage,Object.prototype.toString.call(localStorage),Object.isExtensible(localStorage),typeof __rook_storage]',[True,True,True,True,'[object Storage]',True,'undefined'])
 add('empty','return [localStorage.length,localStorage.getItem("absent"),localStorage.absent===undefined,localStorage.key(0),localStorage.key(4294967295)]',[0,None,True,None,None])
 add('store-overwrite-remove','const s=localStorage;s.setItem("a","one");s.setItem("a","two");const first=[s.length,s.getItem("a")];s.removeItem("a");return [first,s.length,s.getItem("a")]',[[1,'two'],0,None])
 add('separate-local-session','localStorage.setItem("a","local");sessionStorage.setItem("a","session");return [localStorage.a,sessionStorage.a]', ['local','session'])
 add('empty-and-special-keys','const s=localStorage;s.setItem("","");s.setItem("null","N");s.setItem("undefined","U");return [s.length,s.getItem(""),s.getItem(null),s.getItem(undefined)]',[3,'','N','U'])
 add('DOMString-conversion','const s=localStorage;s.setItem(null,undefined);s.setItem(42,{toString(){return "object"}});return [s.getItem("null"),s.getItem(42),s.length]', ['undefined','object',2])
 add('UTF16-keys-and-values',r'const s=localStorage,k="a\ud800\0",v="\udc00\0😀";s.setItem(k,v);return [s.getItem(k)===v,s.key(0)===k,s.getItem(k).length,s.length]',[True,True,4,1])
 add('set-conversion-reentrancy','const s=localStorage,r=[];s.setItem({toString(){r.push("key");s.setItem("inner","v");return "outer"}},{toString(){r.push("value");return "result"}});return [r,s.outer,s.inner,s.length]',[['key','value'],'result','v',2])
 add('conversion-exception-atomic','const s=localStorage;s.setItem("k","old");let e;try{s.setItem("k",{toString(){throw Error("owned")}})}catch(x){e=x.message}return [e,s.k,s.length]',['owned','old',1])
 add('symbols-rejected','const s=localStorage,r=[];for(const f of [()=>s.getItem(Symbol()),()=>s.setItem(Symbol(),"v"),()=>s.setItem("k",Symbol()),()=>s.removeItem(Symbol()),()=>s.key(Symbol())])try{f();r.push("ok")}catch(e){r.push(e.name)}return [r,s.length]',[['TypeError']*5,0])
 add('arguments-and-brands','const s=localStorage,r=[];for(const f of [()=>new Storage(),()=>s.getItem(),()=>s.setItem("k"),()=>s.removeItem(),()=>s.key(),()=>Storage.prototype.getItem.call({}),()=>Object.getOwnPropertyDescriptor(Storage.prototype,"length").get.call(Object.create(Storage.prototype))])try{f();r.push("ok")}catch(e){r.push(e.name)}return r',['TypeError']*7)
 add('property-write-delete','const s=localStorage;s.x=42;s[0]="zero";const a=[s.x,s.getItem("0"),s.length,"x" in s];delete s.x;return [a,s.x===undefined,s.length]',[['42','zero',2,True],True,1])
 add('key-unsigned-conversion','const s=localStorage;s.setItem("a","v");return [s.key(undefined),s.key(null),s.key(4294967296),s.key(-1),s.key(0.8)]',['a','a','a',None,'a'])
 add('keys-and-descriptors','const s=localStorage;s.b="2";s.a="1";return [Object.keys(s).sort(),Object.getOwnPropertyNames(s).sort(),Object.getOwnPropertyDescriptor(s,"a")]',[['a','b'],['a','b'],dict(value='1',writable=True,enumerable=True,configurable=True)])
 add('clear-and-noop','const s=localStorage;s.x="v";s.setItem("x","v");s.removeItem("absent");s.clear();s.clear();return [s.length,s.getItem("x"),Object.keys(s)]',[0,None,[]])
 add('methods-hidden-names','const s=localStorage;s.setItem("getItem","v");s.setItem("length","L");return [typeof s.getItem,s.length,s.getItem("getItem"),s.getItem("length"),Object.getOwnPropertyDescriptor(s,"getItem")===undefined]',['function',2,'v','L',True])
 add('reserved-property-assignment','const s=localStorage;s.clear=7;s.length=42;return [typeof s.clear,s.clear,s.getItem("clear"),s.getItem("length"),s.length]', ['number',7,None,None,0])
 add('reserved-property-deletion','const s=localStorage;s.setItem("clear","v");const a=delete s.clear;return [a,s.getItem("clear"),typeof s.clear]',[True,'v','function'])
 add('proto-key-is-not-prototype','const s=localStorage,p=Object.getPrototypeOf(s);s.setItem("__proto__","v");return [Object.getPrototypeOf(s)===p,s.__proto__===Storage.prototype,s.getItem("__proto__"),Object.getOwnPropertyDescriptor(s,"__proto__")===undefined]',[True,True,'v',True])
 add('symbol-expandos','const s=localStorage,k=Symbol("own");s[k]=123;return [s[k],s.length,Reflect.ownKeys(s).includes(k),delete s[k],s[k]===undefined]',[123,0,True,True,True])
 add('prototype-mutation-still-native','const s=localStorage,read=Storage.prototype.getItem;Object.setPrototypeOf(s,{own:42});s.x="native";return [s.own,read.call(s,"x"),s instanceof Storage]',[42,'native',False])
 add('define-value-coercion','const s=localStorage;Object.defineProperty(s,"x",{value:42});return [s.x,s.getItem("x"),Object.getOwnPropertyDescriptor(s,"x").configurable]',['42','42',True])
 add('define-accessor-rejected','const s=localStorage;let e;try{Object.defineProperty(s,"x",{get:()=>"forged"})}catch(x){e=x.name}return [e,s.x===undefined,s.length]', ['TypeError',True,0])
 add('prevent-extensions','return [Reflect.preventExtensions(localStorage),Object.isExtensible(localStorage)]',[False,True])
 add('no-self-storage-event','let n=0;addEventListener("storage",()=>n++);localStorage.x="v";localStorage.x="v";delete localStorage.x;localStorage.clear();return n',0)
 add('window-getter-brands','const get=Object.getOwnPropertyDescriptor(globalThis,"localStorage").get,r=[];for(const f of [()=>get.call({}),()=>get.call(null),()=>get()])try{f();r.push("ok")}catch(e){r.push(e.name)}return [r,get.call(globalThis)===localStorage]',[['TypeError','ok','ok'],True])
 add('StorageEvent-init-getters-read-once','const calls=[],init={};for(const k of ["bubbles","cancelable","composed","key","newValue","oldValue","storageArea","url"])Object.defineProperty(init,k,{get(){calls.push(k);return undefined}});new StorageEvent("x",init);return calls',["bubbles","cancelable","composed","key","newValue","oldValue","storageArea","url"])
 add('StorageEvent-defaults','const e=new StorageEvent("storage");return [e instanceof Event,e instanceof StorageEvent,e.type,e.key,e.oldValue,e.newValue,e.url,e.storageArea,e.bubbles,e.cancelable,Object.prototype.toString.call(e)]',[True,True,'storage',None,None,None,'',None,False,False,'[object StorageEvent]'])
 add('StorageEvent-init',r'const e=new StorageEvent("owned",{key:"\ud800",oldValue:42,newValue:null,url:"\ud800",storageArea:localStorage,bubbles:true,cancelable:true});e.preventDefault();return [e.key.charCodeAt(0),e.oldValue,e.newValue,e.url.charCodeAt(0),e.storageArea===localStorage,e.bubbles,e.cancelable,e.defaultPrevented]',[55296,'42',None,65533,True,True,True,True])
 add('StorageEvent-null-url','return new StorageEvent("x",{url:null}).url','null')
 add('StorageEvent-invalid-area','const r=[];for(const f of [()=>new StorageEvent(),()=>new StorageEvent(Symbol()),()=>new StorageEvent("x",{storageArea:{}}),()=>Object.getOwnPropertyDescriptor(StorageEvent.prototype,"key").get.call({})])try{f();r.push("ok")}catch(e){r.push(e.name)}return r',['TypeError']*4)
 add('StorageEvent-legacy-init','const e=new StorageEvent("old",{cancelable:true,key:"old"});e.preventDefault();e.initStorageEvent("new",true,false,"k","old","new","https://example.test/",sessionStorage);return [e.type,e.key,e.oldValue,e.newValue,e.url,e.storageArea===sessionStorage,e.bubbles,e.cancelable,e.defaultPrevented]', ['new','k','old','new','https://example.test/',True,True,False,False])
 add('StorageEvent-dispatch-init-noop','const e=new StorageEvent("owned",{key:"before"});let result;addEventListener("owned",x=>{x.initStorageEvent("changed",false,false,"after");result=[x.type,x.key]});dispatchEvent(e);return result',['owned','before'])
 note='Chrome159 native named enumeration includes writable inherited names despite getOwnPropertyDescriptor hiding them; a JavaScript Proxy enumeration uses that descriptor visibility consistently. Full legacy-platform/WebIDL interceptor behavior remains open.'
 add('reserved-name-enumeration','const s=localStorage;s.setItem("getItem","v");s.setItem("length","v");s.setItem("__proto__","v");return Object.keys(s).sort()',[],chrome=['__proto__','getItem'],note=note)
 note='Proxy facade rejects explicitly nonconfigurable named definitions to preserve invariants; Chrome native Storage invokes its setter and ignores descriptor flags. Full legacy-platform internal methods remain open.'
 add('nonconfigurable-definition','const s=localStorage,ok=Reflect.defineProperty(s,"x",{value:"v",configurable:false});return [ok,s.getItem("x")]',[False,None],chrome=[True,'v'],note=note)
 return out

def main():
 binary=Path(sys.argv[1] if len(sys.argv)>1 else R/'target/release/rook').resolve();output=Path(sys.argv[2] if len(sys.argv)>2 else R/'reports/latest/storage-correctness.json');rows=[];corpus=cases()
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def do_GET(self):
   body=b'<!doctype html><p id=ready>Owned storage</p>';self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.send_header('Cache-Control','no-store');self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}';chrome=ChromePipe();client=McpClient([str(binary),'mcp','--allow-loopback-origin',origin]);ctx=None
 paths=[Path(__file__),R/'scripts/mcp_client.py',R/'scripts/chrome_pipe.py',binary,binary.parent/'rook-worker',CHROME,Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
 def tool(n,**kw):return json.loads(client.tool('rook_'+n,kw))
 try:
  client.initialize();sid=tool('session_create')['session'];session,ctx=chrome.create('')
  for i,case in enumerate(corpus):
   url=origin+'/case-'+str(i);tool('navigate',session=sid,url=url);chrome.call('Page.navigate',dict(url=url),session)
   for _ in range(100):
    if chrome.evaluate(session,'location.href==='+json.dumps(url)+'&&document.readyState==="complete"'):break
    time.sleep(.02)
   else:raise RuntimeError('Owned Chrome HTTP navigation timeout')
   clear='Storage.prototype.clear.call(localStorage);Storage.prototype.clear.call(sessionStorage)';tool('evaluate',session=sid,source=clear);chrome.evaluate(session,clear);source='JSON.stringify((()=>{'+case['source']+'})())'
   try:a=json.loads(tool('evaluate',session=sid,source=source)['page']['result'])
   except Exception as e:a={'exception':str(e)}
   try:b=json.loads(chrome.evaluate(session,source))
   except Exception as e:b={'exception':str(e)}
   want=case.get('expected_chrome',case['expected']);row=dict(name=case['name'],native=a,chrome=b,expected=case['expected'],expected_chrome=want,shared_expectation=case['expected']==want,reference_note=case.get('reference_note'),correct=a==case['expected'] and b==want);rows.append(row);print(json.dumps(row),flush=True)
  tool('session_close',session=sid)
 finally:
  client.close()
  if ctx:chrome.call('Target.disposeBrowserContext',dict(browserContextId=ctx))
  chrome.close();server.shutdown();server.server_close();thread.join()
 assert pins()==before;output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='owned actual HTTP same-origin Storage/StorageEvent UTF16/conversion/brand/property contracts against disposable Chrome context with fresh documents and cleared areas. Two declared Proxy interceptor differences. No shared multi-window events/durable profile/IndexedDB/cookies/full WebIDL or browser parity.',input_sha256=before,inputs_unchanged=True,chrome=chrome.version,chrome_returncode=chrome.proc.returncode,corpus=corpus,results=rows),indent=2)+'\n');assert all(r['correct'] for r in rows) and chrome.proc.returncode==0
if __name__=='__main__':main()
