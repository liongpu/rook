#!/usr/bin/env python3
"""Bounded Firefox transport failures, source limits and no retry after timeout."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,queue,threading
from pathlib import Path
from firefox_bidi import FirefoxBiDi,MAX_FRAME
R=Path(__file__).resolve().parents[1]
CLIENTS=[]
def require(ok,message):
    if not ok:raise RuntimeError(message)
class Wire:
    def __init__(self,replies):self.replies=iter(replies);self.sent=[];self.timeouts=[]
    def send(self,value):self.sent.append(value)
    def recv(self,timeout):
        self.timeouts.append(timeout);item=next(self.replies)
        if isinstance(item,Exception):raise item
        return item
def client(replies):
    c=object.__new__(FirefoxBiDi);c.broken=False;c.ws=Wire(replies);c.seq=0;c.metrics=[];c.writes=queue.Queue(maxsize=1);c.writer_thread=threading.Thread(target=c._write,daemon=True);c.writer_thread.start();CLIENTS.append(c);return c
def main():
    rows=[];c=client(['{"type":"success","id":1,"result":{"value":3}}']);require(c.call('owned.test')=={'value':3} and len(c.metrics)==1 and 0<c.ws.timeouts[0]<=10,'Valid BiDi command/metric deadline failed');rows.append(dict(name='bounded-success-and-payload-metrics',correct=True))
    for name,replies in [
        ('wrong-id',['{"type":"success","id":2,"result":{}}']),
        ('boolean-id',['{"type":"success","id":true,"result":{}}']),
        ('non-object',['[]']),
        ('oversized-response',['x'*(MAX_FRAME+1)]),
        ('binary-message',[b'{}']),
        ('event-flood',['{"type":"event","method":"owned.event","params":{}}']*1025),
        ('socket-deadline',[TimeoutError('owned receive deadline')]),
        ('protocol-error',['{"type":"error","id":1,"error":"invalid argument"}']),
    ]:
        c=client(replies)
        try:c.call('owned.test',timeout=.1)
        except (RuntimeError,TimeoutError,ValueError):pass
        else:raise RuntimeError('BiDi transport failed open: '+name)
        require(c.broken and len(c.ws.sent)==1,'Transport error retried or remained usable')
        try:c.call('owned.second')
        except RuntimeError:pass
        else:raise RuntimeError('Broken transport accepted another command')
        require(len(c.ws.sent)==1,'Timeout retried a command');rows.append(dict(name=name,correct=True))
    c=client([])
    try:c.call('owned.test',{'value':'x'*(MAX_FRAME+1)})
    except RuntimeError:pass
    else:raise RuntimeError('Oversized BiDi request accepted')
    require(not c.ws.sent,'Oversized request reached socket');rows.append(dict(name='request-cap-before-write',correct=True))
    c=client([])
    try:c.evaluate('x'*65537)
    except RuntimeError:pass
    else:raise RuntimeError('Oversized common evaluate accepted')
    require(not c.ws.sent,'Oversized source reached socket');rows.append(dict(name='source-cap-before-write',correct=True))
    c=client([]);released=threading.Event()
    class Socket:
        def shutdown(self,how):released.set()
    c.ws.socket=Socket()
    def stalled(frame):
        c.ws.sent.append(frame)
        require(released.wait(1),'Write deadline did not interrupt its owned socket')
    c.ws.send=stalled
    try:c.call('owned.stalled-write',timeout=.02)
    except TimeoutError:pass
    else:raise RuntimeError('Blocked socket write had no deadline')
    require(c.broken and released.is_set() and len(c.ws.sent)==1,'Blocked write was retried or not interrupted');rows.append(dict(name='blocked-write-deadline-shuts-owned-socket',correct=True))
    for c in CLIENTS:
        c.writes.put(None,timeout=1);c.writer_thread.join(timeout=1);require(not c.writer_thread.is_alive(),'Owned protocol writer did not stop')
    paths=[Path(__file__),R/'scripts/firefox_bidi.py',R/'scripts/reference_browser.py',R/'scripts/chrome_pipe.py',R/'build/benchmark-websocket.json'];report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Deterministic bounded adapter protocol/source failure gates using an owned in-memory wire. Actual Firefox navigation, TLS capability, viewport, fresh realm, task outputs and graceful process/profile cleanup are separate native-browser gates.',input_sha256={str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},results=rows)
    (R/'reports/latest/reference-client-checks.json').write_text(json.dumps(report,indent=2)+'\n');print(str(len(rows))+' bounded reference client checks passed')
if __name__=='__main__':main()
