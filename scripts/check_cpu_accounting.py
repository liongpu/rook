#!/usr/bin/env python3
"""Check this host's wait4 aggregation with an owned, waited child/grandchild."""
import datetime
import json
import os
from pathlib import Path
import platform
import resource
import time


def cpu(usage):return usage.ru_utime+usage.ru_stime


def main():
    read_fd,write_fd=os.pipe();child=os.fork()
    if child==0:
        os.close(read_fd)
        grandchild=os.fork()
        if grandchild==0:
            os.close(write_fd);started=time.process_time();value=0
            while time.process_time()-started<.15:value=(value+1)%1000003
            os._exit(0)
        _,status,grandchild_usage=os.wait4(grandchild,0)
        own=resource.getrusage(resource.RUSAGE_SELF)
        data={'own_cpu_s':cpu(own),'waited_grandchild_cpu_s':cpu(grandchild_usage),'grandchild_exit':os.waitstatus_to_exitcode(status)}
        os.write(write_fd,json.dumps(data).encode());os.close(write_fd);os._exit(0)
    os.close(write_fd)
    _,status,usage=os.wait4(child,0)
    data=json.loads(os.read(read_fd,8192));os.close(read_fd)
    expected=data['own_cpu_s']+data['waited_grandchild_cpu_s'];observed=cpu(usage)
    verified=data['grandchild_exit']==0 and os.waitstatus_to_exitcode(status)==0 and observed>=expected*.98 and abs(observed-expected)<.01
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'host':platform.platform(),'scope':'one parent with one waited grandchild; checks wait4 descendant CPU aggregation, not RSS or arbitrary orphan processes','child':data,'expected_self_plus_waited_child_cpu_s':expected,'observed_outer_wait4_cpu_s':observed,'verified_waited_descendant_cpu':verified,'applicability':'Rook broker waits/reaps its sandbox-exec/worker child before exit; threads are part of process CPU. Does not account for unrelated or unjoined external processes.'}
    output=Path('reports/latest/cpu-accounting.json');output.parent.mkdir(parents=True,exist_ok=True);output.write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report,indent=2))
    if not verified:raise SystemExit(1)


if __name__=='__main__':main()
