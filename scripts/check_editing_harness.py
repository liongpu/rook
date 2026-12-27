#!/usr/bin/env python3
"""Owned Unicode pin tampering and CDP read/write deadline/cleanup checks."""
import datetime
import hashlib
import json
import os
from pathlib import Path
import signal
import shutil
import subprocess
import sys
import tempfile
import threading
import time
sys.dont_write_bytecode=True
from chrome_pipe import ChromePipe
ROOT=Path(__file__).resolve().parents[1]


def main():
    manifest=json.loads((ROOT/'build/unicode-editing.json').read_text())
    paths=['scripts/generate_unicode_editing.py','scripts/chrome_pipe.py','scripts/check_editing_harness.py','scripts/build.sh','build/unicode-editing.json',manifest['generated_path'],*manifest['inputs']]
    def inputs():return {name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in paths}
    before=inputs();rows=[]
    def check(name,actual):rows.append({'name':name,'correct':bool(actual)});assert actual,rows[-1]
    for mutation in [None,'crates/rook-dom/data/emoji-data.txt','crates/rook-dom/data/DerivedGeneralCategory.txt',manifest['generated_path'],'licenses/UNICODE-LICENSE-V3.txt']:
        with tempfile.TemporaryDirectory(prefix='unicode-build-check-',dir=ROOT/'target') as directory:
            root=Path(directory)
            for name in ['scripts/generate_unicode_editing.py','build/unicode-editing.json',manifest['generated_path'],*manifest['inputs']]:
                target=root/name;target.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(ROOT/name,target)
            if mutation:
                target=root/mutation;data=bytearray(target.read_bytes());data[0]=data[0]^1;target.write_bytes(data)
            p=subprocess.run([sys.executable,'-O',str(root/'scripts/generate_unicode_editing.py'),'--check'],capture_output=True,text=True,timeout=10)
            check('unicode-build-python-O-'+str(mutation),(p.returncode==0)==(mutation is None))
            rows[-1].update(exit_code=p.returncode,diagnostic=(p.stdout+p.stderr).strip())
    # Deliberately broken peers only, never a browser/user process. Exercise the
    # actual client's bounded IO and explicit private-process-group cleanup.
    for kind in ['partial-frame','backpressure']:
        reader,writer=os.pipe();out_reader,out_writer=os.pipe()
        code='import os,sys,time;'
        if kind=='partial-frame':code+='os.read(int(sys.argv[1]),65536);os.write(int(sys.argv[2]),b"{");'
        code+='time.sleep(30)'
        c=ChromePipe.__new__(ChromePipe);c.writer=writer;c.reader=out_reader;c.seq=0;c.buffer=bytearray();c.stderr_tail=bytearray();c.profile=tempfile.TemporaryDirectory(prefix='cdp-owned-peer-',dir=ROOT/'target');profile=c.profile.name
        c.proc=subprocess.Popen([sys.executable,'-c',code,str(reader),str(out_writer)],pass_fds=(reader,out_writer),stderr=subprocess.PIPE,start_new_session=True)
        os.close(reader);os.close(out_writer);os.set_blocking(writer,False)
        c.stderr_reader=threading.Thread(target=c._stderr,daemon=True);c.stderr_reader.start();expired=False;started=time.monotonic()
        try:
            try:c.call('ping',{'payload':'x'*262144} if kind=='backpressure' else {},timeout=.05)
            except TimeoutError:expired=True
            check('cdp-'+kind+'-bounded-deadline',expired and time.monotonic()-started<2)
        finally:
            os.killpg(c.proc.pid,signal.SIGKILL);c.proc.wait(timeout=5);c.close()
        check('cdp-'+kind+'-reaped-profile-cleaned',c.proc.poll() is not None and not c.stderr_reader.is_alive() and not Path(profile).exists())
    assert before==inputs()
    report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'owned isolated Python -O Unicode input/table/notice tamper checks and actual CDP client read/write deadline/kill/reap probes; not general supply-chain audit/browser performance/security proof','source_sha256':before,'inputs_unchanged':True,'results':rows}
    (ROOT/'reports/latest/editing-harness-checks.json').write_text(json.dumps(report,indent=2)+'\n');print({'checks':len(rows),'correct':sum(r['correct'] for r in rows)})


if __name__=='__main__':main()
