#!/usr/bin/env python3
"""Independent wait4/owned nested-process probes and deterministic race rejection."""
import sys
sys.dont_write_bytecode=True
import datetime,hashlib,json,select,subprocess
from pathlib import Path
import tree_cpu as cpu
R=Path(__file__).resolve().parents[1]
SOURCE=r'''
import os,time,json,sys
held=None
def burn():
 end=time.process_time()+.1
 while time.process_time()<end:sum(i*i for i in range(1000))
def out(value):print(json.dumps(value),flush=True)
out({'ready':True})
for line in sys.stdin:
 command=line.strip()
 if command=='hold':
  rr,rw=os.pipe();sr,sw=os.pipe();pid=os.fork()
  if pid==0:
   os.close(rr);os.close(sw);grand=os.fork()
   if grand==0:burn();os._exit(0)
   _,status,usage=os.wait4(grand,0)
   os.write(rw,json.dumps({'wait4_ms':1000*(usage.ru_utime+usage.ru_stime),'grandchild':grand}).encode());os.close(rw)
   os.read(sr,1);os._exit(0)
  os.close(rw);os.close(sr);packet=json.loads(os.read(rr,4096));os.close(rr);held=(pid,sw);out(dict(packet,child=pid))
 elif command=='release':
  pid,fd=held;os.write(fd,b'x');os.close(fd);_,status,usage=os.wait4(pid,0);held=None;out({'wait4_ms':1000*(usage.ru_utime+usage.ru_stime),'status':os.waitstatus_to_exitcode(status)})
 elif command=='transient':
  pid=os.fork()
  if pid==0:burn();os._exit(0)
  _,status,usage=os.wait4(pid,0);out({'wait4_ms':1000*(usage.ru_utime+usage.ru_stime),'status':os.waitstatus_to_exitcode(status)})
 elif command=='quit':break
if held:
 os.write(held[1],b'x');os.close(held[1]);os.waitpid(held[0],0)
'''
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    rows=[]
    proc=subprocess.Popen([sys.executable,'-u','-c',SOURCE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
    def reply():
        require(select.select([proc.stdout],[],[],5)[0],'Owned CPU probe deadline');return json.loads(proc.stdout.readline(4096))
    def call(command):proc.stdin.write((command+'\n').encode());proc.stdin.flush();return reply()
    try:
        require(reply()=={'ready':True},'Owned process probe failed')
        before=cpu.collect(proc.pid);held=call('hold');live=cpu.collect(proc.pid)
        require(len(live['processes'])==2 and cpu.delta(before,live)>=held['wait4_ms']-2,'Nested waited CPU was missed while its parent was live')
        root=cpu.usage(proc.pid);child=cpu.usage(held['child']);require(root['child_ticks']==0 and child['child_ticks']>0,'Waited CPU ownership is not recursive-on-reap as assumed')
        rows.append(dict(name='live-child-includes-reaped-grandchild-once',correct=True,expected_wait4_ms=held['wait4_ms'],inclusive_delta_ms=cpu.delta(before,live),snapshot=live))
        released=call('release');after=cpu.collect(proc.pid);require(len(after['processes'])==1 and cpu.delta(before,after)>=released['wait4_ms']-2,'Waited child roll lost descendant CPU')
        require(0<=cpu.delta(live,after)<20,'Reap double-counted nested CPU')
        rows.append(dict(name='nested-reap-preserves-inclusive-total',correct=True,expected_wait4_ms=released['wait4_ms'],inclusive_delta_ms=cpu.delta(before,after),reap_transition_ms=cpu.delta(live,after),snapshot=after))
        base=cpu.collect(proc.pid);transient=call('transient');end=cpu.collect(proc.pid);require(set(base['processes'])==set(end['processes']) and cpu.delta(base,end)>=transient['wait4_ms']-2,'Fully transient waited CPU was lost between matching PID inventories')
        _,(numer,denom)=cpu.backend();charged=(end['processes'][proc.pid]['child_ticks']-base['processes'][proc.pid]['child_ticks'])*numer/denom/1e6;require(abs(charged-transient['wait4_ms'])<2,'Mach tick conversion disagrees with independent wait4 seconds')
        rows.append(dict(name='fully-transient-child-and-Mach-timebase-match-wait4',correct=True,expected_wait4_ms=transient['wait4_ms'],charged_ms=charged,inclusive_delta_ms=cpu.delta(base,end),before=base,after=end))
        proc.stdin.write(b'quit\n');proc.stdin.flush();proc.stdin.close();require(proc.wait(timeout=5)==0,'Owned CPU probe did not exit cleanly')
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
    def rejection(name,reader,lister):
        try:cpu.collect(1,read=reader,list_pids=lister,attempts=1)
        except cpu.CpuCoverageError as error:rows.append(dict(name=name,correct=True,rejection=str(error)));return
        raise RuntimeError('CPU observation failed open: '+name)
    count=0
    def rolling(pid):
        nonlocal count
        count+=1;return dict(start=1,own_ticks=count,child_ticks=count)
    rejection('rolling-child-counter-rejected',rolling,lambda root:[1])
    count=0
    def reuse(pid):
        nonlocal count
        count+=1;return dict(start=count,own_ticks=count,child_ticks=0)
    rejection('PID-reuse-rejected',reuse,lambda root:[1])
    count=0
    def inventory(root):
        nonlocal count
        count+=1;return [1] if count==1 else [1,2]
    rejection('changing-inventory-rejected',lambda pid:dict(start=1,own_ticks=1,child_ticks=0),inventory)
    for name,a,b in [('replaced-root-rejected',dict(root_pid=1,root_start=1,inclusive_ticks=10),dict(root_pid=1,root_start=2,inclusive_ticks=20)),('decreasing-inclusive-CPU-rejected',dict(root_pid=1,root_start=1,inclusive_ticks=20),dict(root_pid=1,root_start=1,inclusive_ticks=10))]:
        try:cpu.delta(a,b)
        except cpu.CpuCoverageError as error:rows.append(dict(name=name,correct=True,rejection=str(error)));continue
        raise RuntimeError('CPU delta failed open')
    paths=[Path(__file__),R/'scripts/tree_cpu.py',R/'scripts/benchmark_browsers.py'];report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Owned nested/reaped/fully transient CPU compared to independent wait4, plus deterministic roll/PID/inventory/decreasing-counter rejection. Stable bracketing is a finite-duration observation, not an atomic counter or native hard CPU/RSS quota.',input_sha256={str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},ABI=dict(flavor=4,bytes=296,Mach_timebase=dict(zip(['numer','denom'],cpu.backend()[1]))),owned_probe_source=SOURCE,results=rows)
    (R/'reports/latest/tree-cpu-accounting.json').write_text(json.dumps(report,indent=2)+'\n');print(str(len(rows))+' inclusive process CPU accounting gates passed')
if __name__=='__main__':main()
