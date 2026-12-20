#!/usr/bin/env python3
"""Darwin own + waited-child CPU across live descendants, with race rejection.

The SDK's rusage_info_v4 stores Mach ticks, not nanoseconds on Apple Silicon.
Inclusive counters retain reaped transient descendants. Stable inventories and
unchanged child counters bracket collection to avoid a reap being counted twice.
This remains a finite-duration observation, never an atomic CPU/RSS quota.
"""
import sys
sys.dont_write_bytecode=True
import ctypes,time,psutil
from benchmark_browsers import descendants
class CpuCoverageError(RuntimeError):pass
class Usage(ctypes.Structure):
    _fields_=[('uuid',ctypes.c_uint8*16)]+[(name,ctypes.c_uint64) for name in [
        'user','system','pkg_idle_wkups','interrupt_wkups','pageins','wired_size',
        'resident_size','phys_footprint','start','exit','child_user','child_system',
        'child_pkg_idle_wkups','child_interrupt_wkups','child_pageins','child_elapsed',
        'disk_read','disk_write','qos_default','qos_maintenance','qos_background',
        'qos_utility','qos_legacy','qos_initiated','qos_interactive','billed_system',
        'serviced_system','logical_writes','max_footprint','instructions','cycles',
        'billed_energy','serviced_energy','interval_footprint','runnable_time']]
class Timebase(ctypes.Structure):_fields_=[('numer',ctypes.c_uint32),('denom',ctypes.c_uint32)]
_LIB=None;_TIMEBASE=None
def backend():
    global _LIB,_TIMEBASE
    if _LIB is None:
        if sys.platform!='darwin':raise CpuCoverageError('Inclusive process CPU backend is Darwin-only')
        libproc=ctypes.CDLL('/usr/lib/libproc.dylib',use_errno=True);libproc.proc_pid_rusage.argtypes=[ctypes.c_int,ctypes.c_int,ctypes.c_void_p];libproc.proc_pid_rusage.restype=ctypes.c_int
        lib=ctypes.CDLL('/usr/lib/libSystem.B.dylib');lib.mach_timebase_info.argtypes=[ctypes.POINTER(Timebase)];lib.mach_timebase_info.restype=ctypes.c_int
        value=Timebase()
        if ctypes.sizeof(Usage)!=296 or lib.mach_timebase_info(ctypes.byref(value)) or not value.numer or not value.denom:raise CpuCoverageError('Darwin usage ABI/timebase unavailable')
        _LIB=libproc;_TIMEBASE=(value.numer,value.denom)
    return _LIB,_TIMEBASE
def usage(pid):
    lib,base=backend();value=Usage();ctypes.set_errno(0)
    if lib.proc_pid_rusage(pid,4,ctypes.byref(value)):raise CpuCoverageError('proc_pid_rusage failed for owned PID '+str(pid)+': '+str(ctypes.get_errno()))
    if not value.start or value.exit:raise CpuCoverageError('Exited/unidentified process during CPU collection')
    return dict(start=value.start,own_ticks=value.user+value.system,child_ticks=value.child_user+value.child_system)
def inventory(root):return [root]+[p.pid for p in descendants(root)]
def collect(root,read=usage,list_pids=inventory,attempts=8):
    started=time.monotonic_ns();failures=[]
    for attempt in range(attempts):
        try:
            pids=list_pids(root)
            if len(pids)!=len(set(pids)) or not pids or pids[0]!=root:raise CpuCoverageError('Invalid descendant inventory')
            before={pid:read(pid) for pid in pids}
            if set(list_pids(root))!=set(pids):raise CpuCoverageError('Process inventory changed during CPU collection')
            middle={pid:read(pid) for pid in pids}
            if set(list_pids(root))!=set(pids):raise CpuCoverageError('Process inventory changed after CPU collection')
            after={pid:read(pid) for pid in pids}
            for pid in pids:
                if not(before[pid]['start']==middle[pid]['start']==after[pid]['start']):raise CpuCoverageError('CPU PID identity changed')
                if not(before[pid]['child_ticks']==middle[pid]['child_ticks']==after[pid]['child_ticks']):raise CpuCoverageError('Waited child CPU rolled during collection')
                if not(before[pid]['own_ticks']<=middle[pid]['own_ticks']<=after[pid]['own_ticks']):raise CpuCoverageError('CPU counter decreased')
            if set(list_pids(root))!=set(pids):raise CpuCoverageError('Final CPU process inventory changed')
            return dict(root_pid=root,root_start=middle[root]['start'],processes=middle,inclusive_ticks=sum(x['own_ticks']+x['child_ticks'] for x in middle.values()),attempt=attempt,collection_span_ns=time.monotonic_ns()-started,rejected_attempts=failures)
        except (CpuCoverageError,OSError,psutil.Error) as error:
            failures.append(str(error))
            if attempt+1<attempts:time.sleep(.001)
    raise CpuCoverageError('Could not obtain a stable owned CPU observation: '+repr(failures))
def delta(before,after):
    if (before['root_pid'],before['root_start'])!=(after['root_pid'],after['root_start']):raise CpuCoverageError('CPU root process was replaced')
    ticks=after['inclusive_ticks']-before['inclusive_ticks']
    if ticks<0:raise CpuCoverageError('Inclusive CPU decreased, possible unreaped descendant or inconsistent observation')
    _,base=backend();return ticks*base[0]/base[1]/1e6
