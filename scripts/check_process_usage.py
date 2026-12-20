#!/usr/bin/env python3
"""Compile an independent public-SDK ABI probe for the broker's read-only FFI."""
import sys
sys.dont_write_bytecode = True
import datetime, hashlib, json, subprocess, tempfile
from pathlib import Path
R = Path(__file__).resolve().parents[1]
SOURCE = r'''
#define _DARWIN_C_SOURCE 1
#include <stddef.h>
#include <stdio.h>
#include <sys/resource.h>
#include <mach/mach_time.h>
int main(void) {
 printf("{\"usage_size\":%zu,\"timebase_size\":%zu,\"user\":%zu,\"system\":%zu,\"resident\":%zu,\"start\":%zu,\"exit\":%zu,\"peak\":%zu}\n",
 sizeof(struct rusage_info_v4), sizeof(mach_timebase_info_data_t),
 offsetof(struct rusage_info_v4,ri_user_time),offsetof(struct rusage_info_v4,ri_system_time),
 offsetof(struct rusage_info_v4,ri_resident_size),offsetof(struct rusage_info_v4,ri_proc_start_abstime),
 offsetof(struct rusage_info_v4,ri_proc_exit_abstime),offsetof(struct rusage_info_v4,ri_lifetime_max_phys_footprint));
 return 0;
}
'''
FORK_SOURCE = r'''
#include <errno.h>
#include <stdio.h>
#include <unistd.h>
#include <sys/wait.h>
int main(void) {
 pid_t child=fork(); int error=errno;
 if (child==0) _exit(0);
 if (child>0) waitpid(child,0,0);
 printf("{\"fork_denied\":%s,\"errno\":%d}\n",child<0&&error==EPERM?"true":"false",child<0?error:0);
 return 0;
}
'''
def require(ok, message):
 if not ok: raise RuntimeError(message)
def main():
 require(sys.platform == 'darwin', 'Supported process usage ABI gate is macOS-only')
 paths = [Path(__file__),R/'crates/rook-process/src/lib.rs',R/'crates/rook-process/src/macos.rs',R/'crates/rook-cli/src/worker.rs',R/'Cargo.toml',R/'Cargo.lock']
 pins = lambda: {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
 before = pins()
 sdk = subprocess.check_output(['xcrun','--show-sdk-path'],text=True).strip()
 with tempfile.TemporaryDirectory(prefix='process-abi-',dir=R/'target') as temporary:
  p=Path(temporary);(p/'probe.c').write_text(SOURCE)
  subprocess.run(['xcrun','clang','-std=c11','-Wall','-Wextra','-Werror','-isysroot',sdk,str(p/'probe.c'),'-o',str(p/'probe')],check=True,capture_output=True,timeout=30)
  actual=json.loads(subprocess.check_output([str(p/'probe')],text=True,timeout=5))
  (p/'fork.c').write_text(FORK_SOURCE)
  subprocess.run(['xcrun','clang','-std=c11','-Wall','-Wextra','-Werror','-isysroot',sdk,str(p/'fork.c'),'-o',str(p/'fork')],check=True,capture_output=True,timeout=30)
  control=json.loads(subprocess.check_output([str(p/'fork')],text=True,timeout=5))
  source=(R/'crates/rook-cli/src/worker.rs').read_text();start=source.index('(version 1)');end=source.index('"#',start)
  policy='\n'+source[start:end].replace('{quoted}',json.dumps(str(p/'fork')))
  proc=subprocess.run(['/usr/bin/sandbox-exec','-p',policy,str(p/'fork')],text=True,capture_output=True,timeout=5,env={'TZ':'UTC','LANG':'en_US.UTF-8'},cwd='/')
  require(proc.returncode==0 and not proc.stderr,'Protected native fork gate failed');protected=json.loads(proc.stdout)
  require(control==dict(fork_denied=False,errno=0) and protected==dict(fork_denied=True,errno=1),'Worker policy did not deny direct native fork')
 expected=dict(usage_size=296,timebase_size=8,user=16,system=24,resident=64,start=80,exit=88,peak=240)
 require(actual==expected,('SDK ABI differs from native reader',actual));require(pins()==before,'Process ABI inputs changed')
 headers={str(Path(sdk)/'usr/include'/n):hashlib.sha256((Path(sdk)/'usr/include'/n).read_bytes()).hexdigest() for n in ['sys/resource.h','mach/mach_time.h']}
 report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Independent C public-SDK offsetof/size check for original read-only Rust broker FFI; direct native fork denial under current worker SBPL with only the executable literal changed. One bounded child in unprotected positive control. Not arbitrary OS ABI/escape, kernel hard RSS or security audit proof.',input_sha256=before,inputs_unchanged=True,public_SDK_headers_sha256=headers,probe_source_sha256=hashlib.sha256(SOURCE.encode()).hexdigest(),expected=expected,actual=actual,native_fork=dict(probe_source_sha256=hashlib.sha256(FORK_SOURCE.encode()).hexdigest(),unprotected_control=control,protected=protected,correct=True),correct=True)
 (R/'reports/latest/process-usage-abi.json').write_text(json.dumps(report,indent=2)+'\n');print('8 independent public-SDK ABI checks and controlled native fork denial passed')
if __name__=='__main__':main()
