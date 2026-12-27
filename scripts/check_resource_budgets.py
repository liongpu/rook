#!/usr/bin/env python3
"""Check Rust heap and sampled worker budgets plus a real page's idle ArrayBuffer load."""
import sys
sys.dont_write_bytecode = True
import argparse,datetime,hashlib,json,os,select,signal,subprocess,threading,time
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import psutil
R=Path(__file__).resolve().parents[1]
def require(ok,message):
 if not ok:raise RuntimeError(message)
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()

FIXED_BUFFER_PROBE = '''
const MiB = 1024 * 1024;
const rejects = allocate => {
    try { allocate(); return false; }
    catch (error) { return error instanceof RangeError; }
};
const local = new ArrayBuffer(24 * MiB);
const shared = new SharedArrayBuffer(24 * MiB);
const bytes = new Uint8Array(16 * MiB);
const writable = new Uint8Array(local);
writable[writable.length - 1] = 77;
const data = new Uint8Array(shared);
data[0] = 49;
globalThis.fixedStores = [local, shared, bytes];
JSON.stringify({
    total: local.byteLength + shared.byteLength + bytes.byteLength,
    zeroStaysValid: new ArrayBuffer(0).byteLength === 0,
    fixedRejected: rejects(() => new ArrayBuffer(1)),
    sharedRejected: rejects(() => new SharedArrayBuffer(1)),
    typedRejected: rejects(() => new Uint8Array(MiB)),
    resizeMaxRejected: rejects(() => new ArrayBuffer(0, {maxByteLength: 64 * MiB + 1})),
    growMaxRejected: rejects(() => new SharedArrayBuffer(0, {maxByteLength: 64 * MiB + 1})),
    retainedData: [writable[writable.length - 1], data[0], bytes[0]],
});
'''

def main():
 parser=argparse.ArgumentParser(description=__doc__)
 parser.add_argument('rook',type=Path)
 parser.add_argument('--heap-sandbox',action='store_true',help='Require the strict V8 page-backed quota before sampled RSS retirement')
 parser.add_argument('--output',type=Path,default=R/'reports/latest/resource-budgets.json')
 args=parser.parse_args();binary=args.rook.resolve();worker=binary.with_name('rook-worker')
 paths=[Path(__file__),R/'scripts/check_process_usage.py',R/'Cargo.toml',R/'Cargo.lock',R/'crates/rook-cli/src/resource_guard.rs',R/'crates/rook-cli/src/resources.rs',R/'crates/rook-cli/src/worker.rs',R/'crates/rook-process/src/lib.rs',R/'crates/rook-process/src/macos.rs',R/'crates/rook-protocol/src/lib.rs',R/'crates/rook-worker/src/main.rs',R/'crates/rook-worker/src/heap.rs',R/'crates/rook-runtime/build.rs',R/'crates/rook-runtime/src/allocation_budget.rs',R/'crates/rook-runtime/src/array_buffer_allocator.rs',R/'crates/rook-runtime/src/array_buffer_allocator.cc',R/'crates/rook-runtime/src/lib.rs',binary,worker];pins=lambda:{str(p):sha(p) for p in paths};before=pins();requests=[];rows=[]
 # No other owned workloads are run by this helper. wait4 is independent of
 # proc_pid_rusage and includes the CLI's waited native worker descendants.
 p=subprocess.Popen([str(binary),'resource-check'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
 try:
  require(select.select([p.stdout],[],[],70)[0],'Native resource-check deadline');stdout=p.stdout.read();stderr=p.stderr.read();pid,status,usage=os.wait4(p.pid,0);p.returncode=os.waitstatus_to_exitcode(status)
 finally:
  if p.poll() is None:os.killpg(p.pid,signal.SIGKILL);p.communicate(timeout=3)
 require(p.returncode==0,('Native resource-check failed',stdout.decode(),stderr.decode()));native=json.loads(stdout);require(not stderr,'Unexpected native diagnostic stderr');require(native['limits']==dict(cpu_ns=30_000_000_000,interval_ms=10,peak_footprint_bytes=268435456,resident_bytes=268435456),'Default resource policy changed');require(len(native['results'])==3 and all(r['correct'] for r in native['results']),'Native resource gates incomplete')
 pool=native['worker_pool']
 require(pool['correct'] and pool['limit_bytes']==512*1024*1024 and pool['signal']==9,'Default aggregate RSS policy')
 require(len(pool['last_worker_resident_bytes'])==4 and sum(pool['last_worker_resident_bytes'])>pool['limit_bytes'],'Broker worker pool exceeded its aggregate budget')
 require(all(0<rss<=native['limits']['resident_bytes'] for rss in pool['last_worker_resident_bytes']),'An individual RSS limit could have triggered retirement')
 require(all(pool[key] for key in ('retired_while_idle','scope_storage_cookie_grants_revoked','Reset_Load_rejected','other_worker_healthy','headroom_reused_with_retired_session_held')),'Idle aggregate RSS retirement and recovery')
 heap=native['rust_heap']
 require(heap['correct'] and heap['limit_bytes']==224*1024*1024 and heap['infallible_allocation_signal']==signal.SIGABRT and not heap['sampled_guard_tripped'],'Immediate Rust heap enforcement')
 require(all(heap[key] for key in ('fallible_allocation_reallocation_and_reuse','shared_backing_store_limit_and_reuse','scope_storage_cookie_grants_revoked_while_idle','Reset_Load_rejected','other_worker_healthy')),'Rust heap accounting, idle grant revocation and recovery')
 cpu=next(r for r in native['results'] if r.get('mode')=='--probe-resource-cpu-idle');require(cpu['signal']==9 and cpu['after_Load_idle'] and cpu['last']['cpu_ns']>=30_000_000_000 and cpu['Reset_Load_CPU_preserved']['correct'],'CPU/native/idle/Reset/Load enforcement');waited_cpu=usage.ru_utime+usage.ru_stime;require(29.8<=waited_cpu<=36,('Native CPU disagrees with independent waited tree seconds',waited_cpu));rows.append(dict(name='native CPU agrees with independent wait4 process-tree charge',correct=True,wait4_seconds=waited_cpu,native_cpu_ns=cpu['last']['cpu_ns']))
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*_):pass
  def do_GET(self):
   requests.append(self.path)
   body=b'<input id=name><button id=go>Go</button><p>ready</p>'
   self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin='http://127.0.0.1:'+str(server.server_port)
 agent=subprocess.Popen([str(binary),'agent','--allow-loopback-origin',origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True);sequence=0;owned={};fatal=None
 def children():
  out={}
  for child in psutil.Process(agent.pid).children(recursive=True):
   try:
    if Path(child.exe())==worker:out[child.pid]=child.create_time()
   except psutil.NoSuchProcess:pass
  return out
 def call(method,params=None,ok=True):
  nonlocal sequence
  sequence+=1;agent.stdin.write((json.dumps(dict(id=sequence,method=method,params=params or {}))+'\n').encode());agent.stdin.flush();require(select.select([agent.stdout],[],[],8)[0],'Agent budget gate response deadline');row=json.loads(agent.stdout.readline(524289));require(row['id']==sequence and row['ok'] is ok,(method,row));return row.get('result',row)
 def page(method,session,**kw):return call(method,dict(session=session,**kw))
 try:
  a=call('session.create')['session'];b=call('session.create')['session'];call('navigate',dict(session=a,url=origin+'/a'));page('navigate',b,url=origin+'/b');page('evaluate',b,source="document.cookie='safe=B; Path=/';sessionStorage.setItem('keep','B');globalThis.sentinel=42;'healthy'")
  owned=children();require(len(owned)==2,'Expected exactly two normal sandboxed workers');before_b=set(owned)
  rejected=call('session.create',dict(cpu_ns=10**18,resident_bytes=10**18),ok=False);require('unknown field' in rejected['error'],'Client could override native budgets');rows.append(dict(name='trusted API cannot override fixed per-worker budgets',correct=True))
  fixed=json.loads(page('evaluate',a,source=FIXED_BUFFER_PROBE)['page']['result'])
  require(fixed==dict(total=64*1024*1024,zeroStaysValid=True,fixedRejected=True,sharedRejected=True,typedRejected=True,resizeMaxRejected=True,growMaxRejected=True,retainedData=[77,49,0]),('Fixed backing-store limit or data integrity',fixed))
  independent=page('evaluate',b,source='new ArrayBuffer(64 * 1024 * 1024).byteLength')['page']['result']
  require(independent==str(64*1024*1024),'Separate session shares the backing-store allowance')
  page('navigate',a,url=origin+'/a-reload')
  fresh=page('evaluate',a,source='JSON.stringify([typeof fixedStores,new ArrayBuffer(64 * 1024 * 1024).byteLength])')['page']['result']
  require(json.loads(fresh)==['undefined',64*1024*1024],'Fresh document inherits object state or the old isolate allowance')
  rows.append(dict(name='V8 fixed-store quota is immediate, isolate-local and renewed on navigation',correct=True,observations=fixed))
  if args.heap_sandbox:
   attestation=json.loads(subprocess.check_output([str(binary),'sandbox-check'],timeout=15))
   require(attestation.get('v8_heap_sandbox_enforced') is True,'Strict V8 heap sandbox required')
   page('navigate',a,url=origin+'/idle')
   armed=page('evaluate',a,source="""
    globalThis.retained = [];
    globalThis.idleStatus = "pending";
    const timer = setInterval(() => {
      try {
        const size = 8 * 1024 * 1024;
        const buffer = new Uint8Array(new ArrayBuffer(size, {maxByteLength:2*size}));
        buffer.fill(65);
        retained.push(buffer);
        if (retained.length === 9) { idleStatus = "limit missed"; clearInterval(timer); }
      } catch (error) {
        idleStatus = error.name + ":" + retained.length;
        clearInterval(timer);
      }
    }, 30);
    "armed"
   """)
   require(armed['page']['result']=='armed','Idle quota check did not start')
   time.sleep(1)
   status=page('evaluate',a,source='JSON.stringify([idleStatus,retained[0][0],retained[7][0]])')
   require(json.loads(status['page']['result'])==['RangeError:8',65,65],'Strict page quota or retained data mismatch')
   require(children()==owned,'Strict buffer denial unexpectedly replaced a worker')
   rows.append(dict(name='idle resizable allocation denied synchronously with both workers and contents intact',correct=True))
  else:
   armed=page('evaluate',a,source="globalThis.retained=[];globalThis.pulse=setInterval(()=>{const size=8*1024*1024;const b=new Uint8Array(new ArrayBuffer(size,{maxByteLength:size*2}));b.fill(65);retained.push(b)},30);'armed'");require(armed['page']['result']=='armed','Normal page did not arm idle native memory use');reference=next(n['ref'] for n in armed['page']['snapshot']['nodes'] if n['attributes'].get('id')=='go')
   deadline=time.monotonic()+7;observed_rss={pid:0 for pid in owned}
   while time.monotonic()<deadline:
    live=children()
    for pid in live:
     try:observed_rss[pid]=max(observed_rss.get(pid,0),psutil.Process(pid).memory_info().rss)
     except psutil.NoSuchProcess:pass
    if len(live)==1:break
    time.sleep(.005)
   require(len(live)==1 and set(live)<before_b,'Page allocation did not retire exactly one worker while AI idle')
   failed=call('click',dict(session=a,ref=reference),ok=False);require('memory budget' in failed['error'] or 'footprint budget' in failed['error'],('Stale page action did not see resource error',failed));rows.append(dict(name='real page idle resizable ArrayBuffer memory retires worker and rejects published ref',correct=True,error=failed['error'],independent_sampled_worker_peak_RSS=observed_rss,success_before_trip_heap_bytes=armed['page']['heap_used_bytes']))
  healthy=page('evaluate',b,source="JSON.stringify([sentinel,sessionStorage.getItem('keep'),document.cookie])");require(json.loads(healthy['page']['result'])==[42,'B','safe=B'],'Different session lost state/grants');rows.append(dict(name='other normal page retains DOM/JS/storage/cookie state',correct=True))
  if not args.heap_sandbox:
   call('navigate',dict(session=a,url=origin+'/must-not-request'),ok=False);require('/must-not-request' not in requests,'Retired session dispatched new network request')
  call('session.close',dict(session=a));c=call('session.create')['session'];page('navigate',c,url=origin+'/new');clean=page('evaluate',c,source="JSON.stringify([typeof sentinel,sessionStorage.getItem('keep'),document.cookie])");require(json.loads(clean['page']['result'])==['undefined',None,''],'New session inherited retired/other state');rows.append(dict(name='explicit new session starts clean' if args.heap_sandbox else 'no IO resurrection; explicit new session starts clean',correct=True))
  call('session.close',dict(session=b));call('session.close',dict(session=c));agent.stdin.close();require(agent.wait(timeout=5)==0,'Agent did not close cleanly')
 finally:
  if agent.poll() is None:os.killpg(agent.pid,signal.SIGKILL);agent.communicate(timeout=3)
  server.shutdown();server.server_close();thread.join(timeout=2)
 for pid,created in owned.items():
  try:require(psutil.Process(pid).create_time()!=created,'Owned worker survived budget integration cleanup')
  except psutil.NoSuchProcess:pass
 require(pins()==before,'Resource budget gate input drift')
 report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Shared Rust and tracked V8 backing-store quota, per-isolate V8 backing-store quota, native per-worker CPU/RSS/peak-footprint sampling, and summed worker RSS per broker. Native allocations exercise retirement while AI is idle.',heap_sandbox=args.heap_sandbox,input_sha256=before,inputs_unchanged=True,native=native,results=rows,HTTP_requests=requests,cleanup=dict(clean_exit=agent.returncode==0,owned_initial_workers_reaped=True),fatal_error=fatal,limits=['Strict V8 denies excess resizable stores before sampled retirement.' if args.heap_sandbox else 'This gate uses the normal V8 build. Resizable/growable backing stores and WebAssembly use a separate path from the normal fixed-store quota.','Scheduling gaps and unobserved inter-exec peaks can overshoot the sampled limits.','CPU is whole-worker lifetime. Aggregate RSS sums the managed workers, excluding the broker and independent processes. Kernel hard RSS/CPU, release OS backends and independent audit remain open.'])
 args.output.parent.mkdir(parents=True,exist_ok=True)
 args.output.write_text(json.dumps(report,indent=2)+'\n');print(str(len(rows))+' native accounting and page gates plus 5 native resource-retirement cases passed')
if __name__=='__main__':main()
