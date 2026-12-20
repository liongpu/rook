#!/usr/bin/env python3
"""Bounded native Firefox BiDi client, owned fresh profile and normal sandbox."""
import sys
sys.dont_write_bytecode=True
import json,os,queue,re,signal,socket,subprocess,tempfile,threading,time
from pathlib import Path
import psutil
from websockets.sync.client import connect
R=Path(__file__).resolve().parents[1]
FIREFOX=Path('/Applications/Firefox.app/Contents/MacOS/firefox')
MAX_FRAME=512*1024
PREFS={
    'app.update.auto':False,'app.update.enabled':False,
    'browser.shell.checkDefaultBrowser':False,'browser.startup.page':0,
    'browser.startup.homepage':'about:blank','browser.aboutwelcome.enabled':False,
    'browser.newtabpage.enabled':False,
    'datareporting.healthreport.uploadEnabled':False,
    'datareporting.policy.dataSubmissionEnabled':False,
    'toolkit.telemetry.enabled':False,'toolkit.telemetry.unified':False,
    'network.proxy.type':1,'network.proxy.http':'127.0.0.1','network.proxy.http_port':9,
    'network.proxy.ssl':'127.0.0.1','network.proxy.ssl_port':9,
    'network.proxy.no_proxies_on':'127.0.0.1,localhost',
}
def require(ok,message):
    if not ok:raise RuntimeError(message)
class FirefoxBiDi:
    def __init__(self):
        (R/'target').mkdir(exist_ok=True)
        self.profile=tempfile.TemporaryDirectory(prefix='bidi-firefox-',dir=R/'target')
        self.proc=None;self.ws=None;self.stderr_reader=None;self.writer_thread=None;self.writes=queue.Queue(maxsize=1);self.stderr_tail=bytearray();self.seq=0;self.metrics=[];self.broken=False;self.closed=False;self.endpoint=None;self.ready=threading.Event();self.close_result=None
        profile=Path(self.profile.name);(profile/'user.js').write_text(''.join('user_pref('+json.dumps(k)+','+json.dumps(v)+');\n' for k,v in PREFS.items()))
        self.command=[str(FIREFOX),'--headless','--no-remote','--new-instance','--profile',str(profile),'--remote-debugging-port','0','about:blank']
        # Never inherit a caller's MOZ_* sandbox-disable/logging/crash settings.
        env={k:v for k,v in os.environ.items() if not k.startswith('MOZ_')}
        env.update(MOZ_HEADLESS='1',MOZ_HEADLESS_WIDTH='1280',MOZ_HEADLESS_HEIGHT='720',MOZ_CRASHREPORTER_DISABLE='1',MOZ_CRASHREPORTER_NO_REPORT='1')
        try:
            self.proc=subprocess.Popen(self.command,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,start_new_session=True,env=env)
            self.started=psutil.Process(self.proc.pid).create_time()
            self.stderr_reader=threading.Thread(target=self._stderr,daemon=True);self.stderr_reader.start()
            require(self.ready.wait(15) and self.endpoint is not None,'Firefox BiDi startup failed: '+self.stderr_tail.decode(errors='replace'))
            self.ws=connect(self.endpoint,proxy=None,compression=None,max_size=MAX_FRAME,max_queue=16,open_timeout=5,close_timeout=1,ping_interval=None,legacy=True)
            self.writer_thread=threading.Thread(target=self._write,daemon=True);self.writer_thread.start()
            self.version=self.call('session.new',{'capabilities':{'alwaysMatch':{'acceptInsecureCerts':False,'proxy':{'proxyType':'manual','httpProxy':'127.0.0.1:9','sslProxy':'127.0.0.1:9','noProxy':['127.0.0.1','localhost']}}}})
            require(self.version['capabilities']['acceptInsecureCerts'] is False,'Firefox certificate validation was weakened')
            tree=self.call('browsingContext.getTree')['contexts'];require(len(tree)==1,'Fresh Firefox must have exactly one initial tab');self.context=tree[0]['context']
            self.call('browsingContext.setViewport',{'context':self.context,'viewport':{'width':1280,'height':720},'devicePixelRatio':1})
            self.call('browsingContext.activate',{'context':self.context})
        except BaseException:self.close();raise
    def _stderr(self):
        total=0
        try:
            while True:
                data=os.read(self.proc.stderr.fileno(),4096)
                if not data:break
                total+=len(data);self.stderr_tail.extend(data)
                if len(self.stderr_tail)>8192:del self.stderr_tail[:-8192]
                if self.endpoint is None:
                    found=re.search(rb'WebDriver BiDi listening on ws://127\.0\.0\.1:(\d+)',self.stderr_tail)
                    if found:
                        port=int(found[1]);require(1<=port<=65535,'Invalid owned BiDi port');self.endpoint='ws://127.0.0.1:'+str(port)+'/session';self.ready.set()
                if total>8*1024*1024:
                    os.killpg(self.proc.pid,signal.SIGTERM);break
        finally:self.ready.set()
    def _write(self):
        while True:
            item=self.writes.get()
            if item is None:return
            frame,done,errors=item
            try:self.ws.send(frame)
            except BaseException as error:errors.append(error)
            finally:done.set()
    def _interrupt_socket(self):
        try:self.ws.socket.shutdown(socket.SHUT_RDWR)
        except (AttributeError,OSError):pass
    def call(self,method,params=None,timeout=10):
        require(not self.broken and self.ws is not None,'Firefox BiDi transport is closed')
        self.seq+=1;frame=json.dumps(dict(id=self.seq,method=method,params=params or {}),ensure_ascii=True,separators=(',',':'));size=len(frame.encode());require(size<=MAX_FRAME,'BiDi request size limit exceeded')
        started=time.monotonic();deadline=started+timeout;events=0
        try:
            done=threading.Event();errors=[];self.writes.put_nowait((frame,done,errors))
            if not done.wait(max(0,deadline-time.monotonic())):
                self._interrupt_socket();raise TimeoutError('BiDi write deadline: '+method)
            if errors:raise errors[0]
            while True:
                remaining=deadline-time.monotonic()
                if remaining<=0:raise TimeoutError('BiDi command deadline: '+method)
                raw=self.ws.recv(timeout=remaining);require(isinstance(raw,str) and len(raw.encode())<=MAX_FRAME,'Invalid BiDi text frame');reply=json.loads(raw);require(isinstance(reply,dict),'BiDi message must be an object')
                if 'id' in reply:require(type(reply['id']) is int and reply['id']>=0,'Invalid BiDi response ID')
                if reply.get('id')==self.seq:
                    require(reply.get('type')=='success','BiDi command error: '+repr(reply))
                    require(len(self.metrics)<4096,'BiDi metric count limit exceeded')
                    self.metrics.append(dict(method=method,request_bytes=size,response_bytes=len(raw.encode()),elapsed_ms=(time.monotonic()-started)*1000));return reply.get('result',{})
                require('id' not in reply,'Unexpected BiDi response ID');events+=1;require(events<=1024,'BiDi event count limit exceeded')
        except BaseException:self.broken=True;self._interrupt_socket();raise
    def navigate(self,url):
        return self.call('browsingContext.navigate',{'context':self.context,'url':url,'wait':'complete'})
    def evaluate(self,source):
        require(len(source.encode())<=64*1024,'Common evaluate source quota exceeded')
        result=self.call('script.evaluate',{'expression':source,'target':{'context':self.context},'awaitPromise':False,'resultOwnership':'none'})
        require(result['type']=='success','Firefox page exception: '+repr(result));remote=result['result'];require(remote['type'] in ['string','number','boolean','null','undefined'],'Use JSON.stringify for composite BiDi output')
        return remote.get('value')
    def close(self):
        if self.closed:return self.close_result
        self.closed=True
        children=[];forced=False;forced_pids=[]
        try:
            if self.proc is not None and self.proc.returncode is None:
                try:children=[(p.pid,p.create_time()) for p in psutil.Process(self.proc.pid).children(recursive=True)]
                except psutil.NoSuchProcess:pass
                if self.ws is not None and not self.broken:
                    try:self.call('browser.close',timeout=2)
                    except Exception:pass
                # Keep the parent unreaped until group cleanup so its PID/session
                # ID cannot be recycled underneath an unconditional killpg.
                deadline=time.monotonic()+5
                while time.monotonic()<deadline:
                    try:
                        if psutil.Process(self.proc.pid).status()==psutil.STATUS_ZOMBIE:break
                    except psutil.NoSuchProcess:break
                    time.sleep(.01)
                try:running=psutil.Process(self.proc.pid).status()!=psutil.STATUS_ZOMBIE
                except psutil.NoSuchProcess:running=False
                if running:
                    forced=True;forced_pids.append(dict(pid=self.proc.pid,reason='parent shutdown deadline'))
                    try:os.killpg(self.proc.pid,signal.SIGKILL)
                    except (ProcessLookupError,PermissionError):self.proc.kill()
                self.proc.wait(timeout=5)
                deadline=time.monotonic()+2
                while time.monotonic()<deadline:
                    live=[]
                    for pid,created in children:
                        try:
                            p=psutil.Process(pid)
                            if p.create_time()==created and p.status()!=psutil.STATUS_ZOMBIE:live.append(pid)
                        except psutil.NoSuchProcess:pass
                    if not live:break
                    time.sleep(.01)
                for pid,created in children:
                    try:
                        child=psutil.Process(pid)
                        if child.create_time()==created and child.status()!=psutil.STATUS_ZOMBIE:
                            forced=True;forced_pids.append(dict(pid=pid,reason='surviving owned child after grace period'));child.kill()
                    except psutil.NoSuchProcess:pass
        finally:
            if self.ws is not None:
                self._interrupt_socket()
                try:self.ws.close()
                except Exception:pass
            if self.writer_thread is not None:
                try:self.writes.put_nowait(None)
                except queue.Full:pass
                self.writer_thread.join(timeout=2)
            if self.proc is not None and self.proc.returncode is None:
                self.proc.kill();self.proc.wait()
            if self.stderr_reader is not None:self.stderr_reader.join(timeout=2)
            code=self.proc.returncode if self.proc is not None else None
            self.profile.cleanup();self.close_result=dict(exit_code=code,clean_exit=code==0 and not forced,forced_cleanup=forced,forced_pids=forced_pids,profile_removed=not Path(self.profile.name).exists())
        return self.close_result
