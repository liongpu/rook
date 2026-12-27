#!/usr/bin/env python3
"""Actual AI timer waits through the packaged worker, using stdlib only."""
import json,os,select,signal,subprocess,sys
from pathlib import Path
binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()
p=subprocess.Popen([str(binary),'agent'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,start_new_session=True);sequence=0
def call(method,**params):
 global sequence
 sequence+=1;p.stdin.write(json.dumps(dict(id=sequence,method=method,params=params))+'\n');p.stdin.flush()
 if not select.select([p.stdout],[],[],5)[0]:raise RuntimeError('Precise wait example deadline')
 row=json.loads(p.stdout.readline(524289))
 if row['id']!=sequence or not row['ok']:raise RuntimeError(row)
 return row['result']
try:
 s=call('session.create')['session'];call('load',session=s,html='<p id=out>waiting</p>')
 for n in range(16):
  call('evaluate',session=s,source="document.getElementById('out').removeAttribute('data-ready');setTimeout(()=>{document.getElementById('out').textContent='Hello Rook';document.getElementById('out').setAttribute('data-ready','yes')},4);'armed'")
  if call('wait',session=s,selector='[data-ready]',timeout_ms=1000)['condition_met'] is not True:raise RuntimeError('Timer did not wake AI wait')
 if json.loads(call('extract',session=s,selector='#out')['page']['result'])!=['Hello Rook']:raise RuntimeError('Wrong waited output')
 if call('wait',session=s,selector='[missing]',timeout_ms=1)['condition_met'] is not False:raise RuntimeError('Missing selector matched')
 call('session.close',session=s);p.stdin.close()
 if p.wait(timeout=5)!=0 or p.stderr.read():raise RuntimeError('Worker did not close cleanly')
 print('Hello Rook')
finally:
 if p.poll() is None:
  if not p.stdin.closed:p.stdin.close()
  try:p.wait(timeout=3)
  except subprocess.TimeoutExpired:os.killpg(p.pid,signal.SIGKILL);p.wait(timeout=3)
