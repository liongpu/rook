#!/usr/bin/env python3
"""Public-SDK wake ABI plus actual AI waits, Fetch delivery and descriptor reuse."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,os,select,signal,subprocess,tempfile,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
import psutil
R=Path(__file__).resolve().parents[1]
SOURCE=r'''
#define _DARWIN_C_SOURCE 1
#include <sys/event.h>
#include <sys/time.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#include <fcntl.h>
static int change(int fd,struct kevent64_s *e){return kevent64(fd,e,1,NULL,0,0,NULL);}
int main(void){
 int fd=kqueue();if(fd<0)return 2;
 struct kevent64_s e={0},out={0};e.ident=1;e.filter=EVFILT_USER;e.flags=EV_ADD|EV_CLEAR;if(change(fd,&e))return 3;
 e.flags=0;e.fflags=NOTE_TRIGGER;if(change(fd,&e))return 4;
 e=(struct kevent64_s){0};e.ident=2;e.filter=EVFILT_TIMER;e.flags=EV_ADD|EV_ONESHOT;e.fflags=NOTE_NSECONDS|NOTE_CRITICAL;e.data=1000000000;
 if(change(fd,&e)||kevent64(fd,NULL,0,&out,1,0,NULL)!=1||out.ident!=1||out.filter!=EVFILT_USER||(out.flags&EV_ERROR))return 5;
 e.flags=EV_DELETE;if(change(fd,&e))return 6;
 struct timespec begin,finish;clock_gettime(CLOCK_MONOTONIC,&begin);e.flags=EV_ADD|EV_ONESHOT;e.data=25000000;
 if(kevent64(fd,&e,1,&out,1,0,NULL)!=1||out.ident!=2||out.filter!=EVFILT_TIMER||(out.flags&EV_ERROR))return 7;
 clock_gettime(CLOCK_MONOTONIC,&finish);int64_t elapsed=(finish.tv_sec-begin.tv_sec)*1000000000ll+finish.tv_nsec-begin.tv_nsec;
 struct timespec timeout={.tv_sec=0,.tv_nsec=5000000};clock_gettime(CLOCK_MONOTONIC,&begin);
 if(kevent64(fd,NULL,0,&out,1,0,&timeout)!=0)return 8;
 clock_gettime(CLOCK_MONOTONIC,&finish);int64_t backup=(finish.tv_sec-begin.tv_sec)*1000000000ll+finish.tv_nsec-begin.tv_nsec;
 printf("{\"size\":%zu,\"alignment\":%zu,\"offsets\":[%zu,%zu,%zu,%zu,%zu,%zu,%zu],\"constants\":[%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d,%d],\"timespec_size\":%zu,\"timespec_alignment\":%zu,\"timespec_offsets\":[%zu,%zu],\"native_notify_cancel_timer\":true,\"elapsed_ns\":%lld,\"empty_queue_timeout_ns\":%lld}\n",sizeof(struct kevent64_s),_Alignof(struct kevent64_s),offsetof(struct kevent64_s,ident),offsetof(struct kevent64_s,filter),offsetof(struct kevent64_s,flags),offsetof(struct kevent64_s,fflags),offsetof(struct kevent64_s,data),offsetof(struct kevent64_s,udata),offsetof(struct kevent64_s,ext),EVFILT_USER,EVFILT_TIMER,EV_ADD,EV_DELETE,EV_ONESHOT,EV_CLEAR,EV_ERROR,NOTE_NSECONDS,NOTE_CRITICAL,NOTE_TRIGGER,F_SETFD,FD_CLOEXEC,sizeof(struct timespec),_Alignof(struct timespec),offsetof(struct timespec,tv_sec),offsetof(struct timespec,tv_nsec),(long long)elapsed,(long long)backup);
 close(fd);return 0;
}
'''
def require(ok,message):
 if not ok:raise RuntimeError(message)
def main():
 parser=argparse.ArgumentParser(description=__doc__)
 parser.add_argument('rook',type=Path)
 parser.add_argument('--output',type=Path,default=R/'reports/latest/wake-channel.json')
 args=parser.parse_args();binary=args.rook.resolve();worker=binary.with_name('rook-worker')
 paths=[Path(__file__),R/'scripts/verify_wake_channel.py',R/'build/wake-channel.json',R/'Cargo.toml',R/'Cargo.lock',R/'crates/rook-channel/Cargo.toml',R/'crates/rook-channel/src/lib.rs',R/'crates/rook-channel/src/macos.rs',R/'crates/rook-worker/src/main.rs',R/'crates/rook-cli/src/worker.rs',binary,worker];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins();rows=[];requests=[]
 sdk=Path(subprocess.check_output(['xcrun','--show-sdk-path'],text=True).strip())
 with tempfile.TemporaryDirectory(prefix='wake-abi-',dir=R/'target') as temporary:
  d=Path(temporary);(d/'probe.c').write_text(SOURCE);subprocess.run(['xcrun','clang','-std=c11','-Wall','-Wextra','-Werror','-isysroot',str(sdk),str(d/'probe.c'),'-o',str(d/'probe')],check=True,capture_output=True,timeout=30)
  source=(R/'crates/rook-cli/src/worker.rs').read_text();start=source.index('(version 1)');end=source.index('"#',start);policy='\n'+source[start:end].replace('{quoted}',json.dumps(str(d/'probe')))
  p=subprocess.run(['/usr/bin/sandbox-exec','-p',policy,str(d/'probe')],capture_output=True,text=True,timeout=5,env={'TZ':'UTC','LANG':'en_US.UTF-8'},cwd='/');require(p.returncode==0 and not p.stderr,('Native wake SDK/profile probe failed',p.returncode,p.stdout,p.stderr));abi=json.loads(p.stdout)
 expected=dict(size=48,alignment=8,offsets=[0,8,10,12,16,24,32],constants=[-10,-7,1,2,16,32,16384,4,32,16777216,2,1],timespec_size=16,timespec_alignment=8,timespec_offsets=[0,8]);require({k:abi[k] for k in expected}==expected,'Native wake SDK ABI/constants changed');require(abi['native_notify_cancel_timer'] and 25_000_000<=abi['elapsed_ns']<2_000_000_000,'Native wake notification/cancel/finite timer failed');rows.append(dict(name='public-SDK ABI and user notification/timer cancellation under current worker policy',correct=True))
 require(5_000_000<=abi['empty_queue_timeout_ns']<2_000_000_000,'Native deadline returned early or failed to wake without a timer event');rows.append(dict(name='finite syscall receive exits on an empty queue under current worker policy',correct=True))
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*_):pass
  def do_GET(self):
   requests.append(self.path);body=b'<button id=go>Go</button><p id=out>ready</p>'
   if self.path=='/data':time.sleep(.015);body=b'network-woke'
   self.send_response(200);self.send_header('Content-Type','text/plain' if self.path=='/data' else 'text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port)
 agent=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True);sequence=0;owned={};initial_fds={};fatal=None
 def call(method,params=None,ok=True):
  nonlocal sequence
  sequence+=1;agent.stdin.write((json.dumps(dict(id=sequence,method=method,params=params or {}))+'\n').encode());agent.stdin.flush();require(select.select([agent.stdout],[],[],8)[0],'Wake agent response deadline');row=json.loads(agent.stdout.readline(524289));require(row['id']==sequence and row['ok'] is ok,(method,row));return row.get('result',row)
 def page(method,s,**kw):return call(method,dict(session=s,**kw))
 def workers():
  out={}
  for child in psutil.Process(agent.pid).children(recursive=True):
   try:
    if Path(child.exe())==worker:out[child.pid]=child.create_time()
   except psutil.NoSuchProcess:pass
  return out
 try:
  a=call('session.create')['session'];b=call('session.create')['session'];page('navigate',a,url=origin+'/a');page('navigate',b,url=origin+'/b');page('evaluate',b,source="globalThis.sentinel=42;sessionStorage.setItem('keep','B');'healthy'")
  owned=workers();require(len(owned)==2,'Expected two owned workers');initial_fds={pid:psutil.Process(pid).num_fds() for pid in owned}
  armed=page('evaluate',a,source="setTimeout(()=>document.body.setAttribute('data-ready','yes'),25);'armed'");oldref=next(n['ref'] for n in armed['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go');ready=page('wait',a,selector='[data-ready]',timeout_ms=1000);require(ready['condition_met'] is True,'Actual page timer wait failed');stale=call('click',dict(session=a,ref=oldref),ok=False);require('reference' in stale['error'] or 'stale' in stale['error'],('Wait did not invalidate old refs',stale));rows.append(dict(name='real25ms page timer and wait invalidate published action refs',correct=True))
  for n in range(128):
   page('evaluate',a,source="document.body.removeAttribute('data-ready');setTimeout(()=>document.body.setAttribute('data-ready','yes'),3);'armed'");require(page('wait',a,selector='[data-ready]',timeout_ms=1000)['condition_met'] is True,('Repeated timer missed wake',n))
  final_fds={pid:psutil.Process(pid).num_fds() for pid in owned};require(final_fds==initial_fds,('Worker descriptor growth',initial_fds,final_fds));rows.append(dict(name='128 actual page timer waits reuse bounded descriptors',correct=True,initial_FDs=initial_fds,final_FDs=final_fds))
  page('evaluate',a,source="fetch('/data').then(r=>r.text()).then(t=>{document.getElementById('out').textContent=t;document.body.setAttribute('data-network','done')});'fetching'");require(page('wait',a,selector='[data-network]',timeout_ms=1000)['condition_met'] is True,'Fetch delivery did not wake active wait');require(page('evaluate',a,source="document.getElementById('out').textContent")['page']['result']=='network-woke','Wrong Fetch result');require(requests.count('/data')==1,'Fetch duplicated IO');rows.append(dict(name='broker Fetch delivery wakes native wait without duplicate network IO',correct=True))
  begin=time.monotonic();missing=page('wait',a,selector='[missing]',timeout_ms=25);elapsed=(time.monotonic()-begin)*1000;require(missing['condition_met'] is False and elapsed>=25,'Missing selector returned early or true');require(page('evaluate',a,source='6*7')['page']['result']=='42','Timeout broke realm');rows.append(dict(name='selector timeout respects deadline and preserves realm',correct=True,observed_roundtrip_ms=elapsed))
  require(json.loads(page('evaluate',b,source="JSON.stringify([sentinel,sessionStorage.getItem('keep')])")['page']['result'])==[42,'B'],'Other worker state changed');rows.append(dict(name='other normal session retains JS and storage state',correct=True));require(workers()==owned,'Wake tests replaced worker identity')
  page('session.close',a);page('session.close',b);agent.stdin.close();require(agent.wait(timeout=5)==0,'Agent did not close cleanly');require(not agent.stderr.read(),'Unexpected agent diagnostics')
 finally:
  if agent.poll() is None:os.killpg(agent.pid,signal.SIGKILL);agent.communicate(timeout=3)
  server.shutdown();server.server_close();thread.join(timeout=2)
 for pid,created in owned.items():
  try:require(psutil.Process(pid).create_time()!=created,'Owned wake worker survived cleanup')
  except psutil.NoSuchProcess:pass
 require(pins()==before,'Wake gate input drift');headers={str(sdk/'usr/include'/n):hashlib.sha256((sdk/'usr/include'/n).read_bytes()).hexdigest() for n in ['sys/event.h','sys/fcntl.h','sys/_types/_timespec.h']}
 report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Bounded worker input with a finite precise timer during explicit AI Wait. The worker watchdog shares the same wake implementation. Independent public SDK ABI/native event probes and actual timer/Fetch/ref/session/descriptor checks; no full browser/security/energy/real-time guarantee.',input_sha256=before,inputs_unchanged=True,public_SDK_headers_sha256=headers,probe_source_sha256=hashlib.sha256(SOURCE.encode()).hexdigest(),native=abi,expected_ABI=expected,results=rows,HTTP_requests=requests,cleanup=dict(clean_exit=agent.returncode==0,owned_initial_workers_reaped=True),fatal_error=fatal,limits=['At most two worker-owned close-on-exec kernel queues, one for input and one for the watchdog, with fixed user/timer IDs and bounded Rust channel state.','Critical timers reduce coalescing while an explicit AI wait or an armed watchdog deadline is pending. The finite receive also uses the remaining monotonic interval as the syscall timeout. Ordinary receives use the standard channel. More precise wakes can cost energy; battery/power and supported release backends remain unverified.','Host scheduling can still overshoot. Monotonic checks prevent an early timeout; timer/notification cancellation and FIFO checks do not establish full task-source/WebIDL/OS-escape or independent audit proof.']);args.output.write_text(json.dumps(report,indent=2)+'\n');print(str(len(rows))+' native wake ABI/actual page/Fetch/ref/descriptor/session gates passed')
if __name__=='__main__':main()
