#!/usr/bin/env python3
"""Common navigation/synchronous JSON evaluation boundary for owned references."""
import sys
sys.dont_write_bytecode=True
import json,time
from pathlib import Path
from chrome_pipe import ChromePipe
from mcp_client import McpClient
def require(ok,message):
    if not ok:raise RuntimeError(message)
class ReferenceBrowser:
    def __init__(self,engine,rook,origin,additional_origins=(),*,capture_snapshot=None,automatic_frames=True):
        self.engine=engine;self.origin=origin;self.client=None;self.healthy=True;self.closed=False;self.close_result=None
        self.capture_snapshot = capture_snapshot
        try:
            if engine=='rook':
                command = [str(Path(rook).resolve()), "mcp"]
                for allowed in (origin, *additional_origins):
                    command.extend(("--allow-loopback-origin", allowed))
                self.client = McpClient(command)
                self.metadata = self.client.initialize()
                properties = next(t['inputSchema']['properties'] for t in self.metadata['tools']
                                  if t['name'] == 'rook_session_create')
                options = {'automatic_frames': False} if not automatic_frames and 'automatic_frames' in properties else {}
                self.session = json.loads(self.client.tool("rook_session_create",options))["session"]
                self.proc = self.client.proc
                self.viewport = None
            elif engine=='chrome':
                self.client=ChromePipe();self.client.track_metrics=True;self.session,self.context=self.client.create('');self.proc=self.client.proc;self.metadata=self.client.version
                self.client.call('Emulation.setDeviceMetricsOverride',dict(width=1280,height=720,deviceScaleFactor=1,mobile=False),self.session)
                self.client.call('Emulation.setEmulatedMedia',dict(features=[dict(name='prefers-color-scheme',value='light')]),self.session)
                self.viewport=json.loads(self.evaluate('JSON.stringify([innerWidth,innerHeight,devicePixelRatio,matchMedia("(prefers-color-scheme: light)").matches])'))
            elif engine=='firefox':
                from firefox_bidi import FirefoxBiDi
                self.client=FirefoxBiDi();self.proc=self.client.proc;self.metadata=self.client.version;self.viewport=json.loads(self.evaluate('JSON.stringify([innerWidth,innerHeight,devicePixelRatio,matchMedia("(prefers-color-scheme: light)").matches])'))
            else:raise ValueError('Unknown reference engine')
            if self.viewport is not None:require(self.viewport==[1280,720,1,True],'Reference viewport/color mismatch')
        except BaseException:self.close();raise
    @property
    def metrics(self):return self.client.metrics
    def rook_page_call(self, tool, **params):
        if self.capture_snapshot is False:
            params['capture_snapshot'] = False
        result = json.loads(self.client.tool(tool, dict(session=self.session, **params)))
        if self.capture_snapshot is not None:
            require(('snapshot' in result['page']) == self.capture_snapshot, 'Rook snapshot mode mismatch')
        return result
    def navigate(self,url):
        require(url.startswith(self.origin+'/'),'Only owned fixture URLs are allowed')
        if self.engine=='rook':
            result=self.rook_page_call('rook_navigate', url=url)
            if self.viewport is None:
                self.viewport=json.loads(self.evaluate('JSON.stringify([innerWidth,innerHeight,devicePixelRatio,matchMedia("(prefers-color-scheme: light)").matches])'));require(self.viewport==[1280,720,1,True],'Rook viewport/color mismatch')
            return result
        if self.engine=='firefox':return self.client.navigate(url)
        reply=self.client.call('Page.navigate',{'url':url},self.session);require(not reply.get('errorText'),'Chrome navigation failed '+repr(reply));loader=reply.get('loaderId');require(loader,'Fresh document loader required')
        deadline=time.monotonic()+10
        while time.monotonic()<deadline:
            frame=self.client.call('Page.getFrameTree',session=self.session)['frameTree']['frame']
            if frame.get('loaderId')==loader and frame.get('url')==url and self.evaluate('document.readyState')=='complete':return reply
            time.sleep(.001)
        raise TimeoutError('Chrome complete-document deadline')
    def evaluate(self,source):
        require(len(source.encode())<=64*1024,'Common source cap exceeded')
        if self.engine=='rook':return self.rook_page_call('rook_evaluate', source=source)['page']['result']
        if self.engine=='firefox':return self.client.evaluate(source)
        reply=self.client.call('Runtime.evaluate',dict(expression=source,returnByValue=True,awaitPromise=False),self.session);require('exceptionDetails' not in reply,'Chrome page exception '+repr(reply));return reply['result'].get('value')
    def close(self):
        if self.closed:return self.close_result
        self.closed=True
        if self.client is None:return None
        if self.engine=='rook':
            try:
                if getattr(self,'session',None):self.client.tool('rook_session_close',dict(session=self.session))
                self.client.close()
            finally:
                if self.client.proc.poll() is None:self.client.abort()
            self.close_result=dict(exit_code=self.client.proc.returncode,clean_exit=self.client.proc.returncode==0)
        elif self.engine=='firefox':self.close_result=self.client.close()
        else:
            profile=self.client.profile.name;context=getattr(self,'context',None)
            dispose=dict(required=context is not None,acknowledged=False,context_absent=False,error=None)
            try:
                if context is not None:
                    self.client.call('Target.disposeBrowserContext',dict(browserContextId=context),timeout=3)
                    dispose['acknowledged']=True
                    contexts=self.client.call('Target.getBrowserContexts',timeout=2)['browserContextIds']
                    dispose['context_absent']=context not in contexts
            except Exception as error:dispose['error']=repr(error)
            finally:self.client.close()
            self.close_result=dict(exit_code=self.client.proc.returncode,clean_exit=self.client.proc.returncode==0 and (not dispose['required'] or dispose['acknowledged'] and dispose['context_absent']),profile_removed=not Path(profile).exists(),context_disposal=dispose,close_status=self.client.close_status)
        self.close_result.update(root_pid=self.client.proc.pid,stderr_tail=self.client.stderr_tail.decode(errors='replace'))
        return self.close_result
