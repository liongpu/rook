#!/usr/bin/env python3
"""Owned, bounded stdlib CDP pipe client for fresh-profile Chrome references.

No TCP debugging port, user profile, sandbox override or external package.
Only one synchronous command is outstanding. Events are bounded/discarded.
"""
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
CHROME = Path('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome')


class ChromePipe:
    def __init__(self):
        (ROOT/'target').mkdir(exist_ok=True)
        self.profile = tempfile.TemporaryDirectory(prefix='editing-chrome-', dir=ROOT/'target')
        child_read, self.writer = os.pipe()
        self.reader, child_write = os.pipe()
        # The exec helper runs single-threaded in its own process/session. This
        # avoids Python preexec_fn in the threaded fixture harness. Chrome's pipe
        # protocol specifically requires input FD 3 and output FD 4.
        code = 'import os,sys,fcntl; r=fcntl.fcntl(int(sys.argv[1]),fcntl.F_DUPFD,10); w=fcntl.fcntl(int(sys.argv[2]),fcntl.F_DUPFD,10); os.dup2(r,3); os.dup2(w,4); os.close(r); os.close(w); os.execv(sys.argv[3],sys.argv[3:])'
        flags = ['--headless','--no-first-run','--no-default-browser-check',
                 '--disable-background-networking','--disable-component-update',
                 '--disable-sync','--disable-extensions','--remote-debugging-pipe',
                 '--user-data-dir='+self.profile.name,
                 '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','about:blank']
        try:
            self.proc = subprocess.Popen([sys.executable,'-c',code,str(child_read),str(child_write),str(CHROME),*flags],
                                         pass_fds=(child_read,child_write),stdout=subprocess.DEVNULL,
                                         stderr=subprocess.PIPE,start_new_session=True)
        except BaseException:
            os.close(self.writer); os.close(self.reader); self.profile.cleanup(); raise
        finally:
            os.close(child_read); os.close(child_write)
        os.set_blocking(self.writer,False)
        self.buffer = bytearray(); self.stderr_tail = bytearray(); self.seq = 0
        self.track_metrics = False; self.metrics = []
        self.stderr_reader = threading.Thread(target=self._stderr,daemon=True); self.stderr_reader.start()
        try: self.version = self.call('Browser.getVersion')
        except BaseException: self.close(); raise

    def _stderr(self):
        while True:
            data = self.proc.stderr.read(4096)
            if not data: return
            self.stderr_tail.extend(data)
            if len(self.stderr_tail)>8192: del self.stderr_tail[:-8192]

    def call(self, method, params=None, session=None, timeout=10):
        self.seq += 1
        request = {'id':self.seq,'method':method,'params':params or {}}
        if session: request['sessionId'] = session
        frame = json.dumps(request,ensure_ascii=True,separators=(',',':')).encode()+b'\0'
        if len(frame)>512*1024: raise ValueError('CDP request limit exceeded')
        started = time.monotonic(); deadline = started+timeout;at = 0
        while at<len(frame):
            remaining=deadline-time.monotonic()
            if remaining<=0 or not select.select([],[self.writer],[],max(0,remaining))[1]:raise TimeoutError('CDP write deadline: '+method)
            try:at+=os.write(self.writer,frame[at:at+65536])
            except BlockingIOError:pass
        events = 0
        while True:
            end = self.buffer.find(0)
            if end>=0:
                raw = bytes(self.buffer[:end]); del self.buffer[:end+1]
                reply = json.loads(raw)
                if reply.get('id')==self.seq:
                    if 'error' in reply: raise RuntimeError('CDP error: '+repr(reply))
                    if self.track_metrics:
                        if len(self.metrics)>=4096:raise RuntimeError('CDP metric count limit exceeded')
                        self.metrics.append(dict(method=method,request_bytes=len(frame),response_bytes=len(raw)+1,elapsed_ms=(time.monotonic()-started)*1000))
                    return reply.get('result',{})
                events += 1
                if events>1024: raise RuntimeError('CDP event count limit exceeded')
                continue
            remaining = deadline-time.monotonic()
            if remaining<=0 or not select.select([self.reader],[],[],max(0,remaining))[0]: raise TimeoutError('CDP deadline: '+method)
            data = os.read(self.reader,65536)
            if not data: raise RuntimeError('CDP pipe closed: '+self.stderr_tail.decode(errors='replace'))
            self.buffer.extend(data)
            if len(self.buffer)>512*1024: raise RuntimeError('CDP frame limit exceeded')

    def create(self, html):
        context = self.call('Target.createBrowserContext',{'disposeOnDetach':True})['browserContextId']
        target = self.call('Target.createTarget',{'url':'about:blank','browserContextId':context})['targetId']
        session = self.call('Target.attachToTarget',{'targetId':target,'flatten':True})['sessionId']
        self.call('Page.enable',session=session)
        self.call('Target.activateTarget',{'targetId':target})
        frame = self.call('Page.getFrameTree',session=session)['frameTree']['frame']['id']
        self.call('Page.setDocumentContent',{'frameId':frame,'html':'<!doctype html><html><body>'+html+'</body></html>'},session)
        self.evaluate(session,'document.body.offsetHeight;document.readyState')
        self.wait_for_focus(session)
        return session,context

    def wait_for_focus(self, session, timeout=1):
        # Target.activateTarget acknowledges activation before all lifecycle
        # work necessarily reaches the document. Observe actual focus before
        # using this target for an input oracle; never emulate/skip the gate.
        if not 0 < timeout <= 1:
            raise ValueError('Chrome focus readiness timeout must be 0..1s')
        deadline = time.monotonic()+timeout
        while True:
            remaining = deadline-time.monotonic()
            if remaining <= 0:
                raise RuntimeError('Chrome input oracle document is inactive')
            if self.evaluate(session, 'document.hasFocus()', timeout=remaining) is True:
                return
            remaining = deadline-time.monotonic()
            if remaining <= 0:
                raise RuntimeError('Chrome input oracle document is inactive')
            time.sleep(min(.002, remaining))

    def evaluate(self, session, expression, timeout=10):
        reply = self.call('Runtime.evaluate',{'expression':expression,'returnByValue':True,'awaitPromise':True},session,timeout=timeout)
        if 'exceptionDetails' in reply: raise RuntimeError('Chrome page exception: '+repr(reply))
        return reply['result'].get('value')

    def press(self, session, key):
        codes = {'Enter':13,'Escape':27,' ':32,'Backspace':8,'Delete':46,'ArrowLeft':37,'ArrowRight':39,'ArrowUp':38,'ArrowDown':40,'Home':36,'End':35,'PageUp':33,'PageDown':34}
        code = 'Space' if key==' ' else 'Key'+key.upper() if len(key)==1 and key.isascii() and key.isalpha() else 'Digit'+key if len(key)==1 and key.isascii() and key.isdigit() else '' if len(key)==1 else key
        vk = codes.get(key,ord(key.upper()) if len(key)==1 and key.isascii() and key.isalnum() else 0)
        params = {'key':key,'code':code,'windowsVirtualKeyCode':vk}
        text = '\r' if key=='Enter' else key if len(key)==1 else ''
        self.call('Input.dispatchKeyEvent',{'type':'keyDown',**params,**({'text':text,'unmodifiedText':text} if text else {})},session)
        self.call('Input.dispatchKeyEvent',{'type':'keyUp',**params},session)

    def close(self):
        started = time.monotonic()
        self.close_status = {'graceful_wait_timeout': False}
        try:
            if self.proc.poll() is None:
                try: self.call('Browser.close',timeout=2)
                except (RuntimeError,TimeoutError,BrokenPipeError): pass
                # Allow natural teardown, including Chrome's own watchdog,
                # before our owned-group fallback. Nonzero exits still fail.
                try: self.proc.wait(timeout=15)
                except subprocess.TimeoutExpired: self.close_status['graceful_wait_timeout'] = True
        finally:
            self.close_status['exit_before_group_cleanup'] = self.proc.poll()
            try: os.killpg(self.proc.pid,signal.SIGKILL)
            except ProcessLookupError: pass
            self.proc.wait(); self.stderr_reader.join(timeout=2)
            os.close(self.writer); os.close(self.reader); self.profile.cleanup()
            self.close_status.update(final_exit_code=self.proc.returncode, elapsed_s=time.monotonic()-started)
