#!/usr/bin/env python3
"""Actual private native pre-input barrier and fresh managed-worker startup gates."""
import argparse,datetime,hashlib,json,select,subprocess,sys,tempfile,time
from pathlib import Path
sys.dont_write_bytecode=True
from mcp_client import McpClient
R=Path(__file__).resolve().parents[1]
READY=b'rook-worker-ready-v2\n'
START=b'rook-parent-start-v1\n'
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    parser=argparse.ArgumentParser();parser.add_argument('rook');parser.add_argument('--heap-sandbox',action='store_true');parser.add_argument('--previous-worker',type=Path);parser.add_argument('--output',default='reports/latest/worker-bootstrap.json');args=parser.parse_args()
    binary=Path(args.rook).resolve();worker=binary.with_name('rook-worker');rows=[];cleanup=[]
    paths=[Path(__file__),R/'scripts/mcp_client.py',R/'crates/rook-cli/src/worker.rs',R/'crates/rook-cli/src/worker_output.rs',R/'crates/rook-cli/src/resource_guard.rs',R/'crates/rook-worker/src/main.rs',R/'crates/rook-protocol/src/lib.rs',binary,worker]
    if args.previous_worker:
        args.previous_worker=args.previous_worker.resolve(strict=True)
        require(args.previous_worker!=worker,'Previous worker must be distinct')
        paths.append(args.previous_worker)
    pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest()for p in paths};before=pins()
    text=(R/'crates/rook-cli/src/worker.rs').read_text();a=text.index('(version 1)');b=text.index('"#',a);policy='\n'+text[a:b].replace('{quoted}',json.dumps(str(worker)))
    temporary=tempfile.TemporaryDirectory(prefix="bootstrap-native-",dir=R/"target");sentinel=Path(temporary.name)/"owned.txt";sentinel.write_text("Owned bootstrap sentinel")
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='Six direct actual native worker barriers under exact current SBPL, and32 fresh managed two-session MCP worlds. No page/probe or request parsing may precede the private acknowledgement; malformed/missing acknowledgements reject. Managed positive startup does not establish absence of all scheduling races, hard native isolation, fuzz/audit or performance parity.',input_sha256=before,results=rows,cleanup=cleanup,fatal_error=None)
    try:
        for case in ['EOF-before-ack','wrong-ack','short-ack','JSON-instead-of-ack','valid-ack','fragmented-ack']:
            p=subprocess.Popen(['/usr/bin/sandbox-exec','-p',policy,str(worker),'--probe-sandbox',str(sentinel),'--broker-handshake'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env={'TZ':'UTC','LANG':'en_US.UTF-8'},cwd='/')
            try:
                require(select.select([p.stdout],[],[],3)[0],'Native ready header deadline')
                hello=p.stdout.readline(65);require(hello==READY,('Native ready header',hello))
                if case=='fragmented-ack':p.stdin.write(START[:5]);p.stdin.flush()
                time.sleep(.04)
                blocked=p.poll() is None and not select.select([p.stdout],[],[],0)[0]
                require(blocked,case+' executed probe before full acknowledgement')
                if case=='wrong-ack':p.stdin.write(b'X'*len(START))
                elif case=='short-ack':p.stdin.write(START[:5])
                elif case=='JSON-instead-of-ack':p.stdin.write(b'{"html":"must-not-execute-before-ack"}')
                elif case=='valid-ack':p.stdin.write(START)
                elif case=='fragmented-ack':p.stdin.write(START[5:])
                p.stdin.close();p.stdin=None
                out,err=p.communicate(timeout=5)
                valid=case in ['valid-ack','fragmented-ack'];actual=json.loads(out) if valid else out.decode()
                expected=dict(read_denied=True,write_denied=True,network_denied=True,process_denied=True) if valid else ''
                if valid and args.heap_sandbox:expected['v8_heap_sandbox_enforced']=True
                correct=actual==expected and p.returncode==(0 if valid else 1) and not err
                row=dict(name=case,ready=hello.decode(),blocked_before_ack=blocked,returncode=p.returncode,actual=actual,expected=expected,stderr=err.decode(),correct=correct);rows.append(row);require(correct,row)
            finally:
                natural=p.poll() is not None
                if p.poll() is None:p.kill();p.communicate(timeout=3)
                cleanup.append(dict(name=case,natural_exit=natural,returncode=p.returncode))
        for index in range(32):
            c=McpClient([str(binary),'mcp'])
            try:
                c.initialize();tool=lambda n,**kw:json.loads(c.tool('rook_'+n,kw))
                a=tool('session_create')['session'];b=tool('session_create')['session']
                tool('load',session=a,html='<input id=x value=A>');tool('load',session=b,html='<input id=x value=B>')
                tool('evaluate',session=a,source='globalThis.kept=42;document.getElementById("x").value="owned"')
                actual=[tool('evaluate',session=a,source='JSON.stringify([kept,document.getElementById("x").value])')['page']['result'],tool('evaluate',session=b,source='JSON.stringify([typeof kept,document.getElementById("x").value])')['page']['result']]
                expected=['[42,"owned"]','["undefined","B"]'];row=dict(name='fresh-two-session-'+str(index),actual=actual,expected=expected,correct=actual==expected);rows.append(row);require(row['correct'],row)
                tool('session_close',session=a);tool('session_close',session=b)
            finally:
                c.close();cleanup.append(dict(name='fresh-two-session-'+str(index),natural_exit=c.proc.returncode==0,returncode=c.proc.returncode))
        require(len(rows)==38 and len(cleanup)==38,'Complete native/bootstrap startup inventory')
        require(all(x['natural_exit']for x in cleanup),'Bootstrap worker/client cleanup')
        if args.previous_worker:
            # Copy the trusted test binaries into an owned install directory so
            # the broker finds the actual old executable as its sibling.
            import shutil
            install=Path(temporary.name)/'mixed-pair'
            install.mkdir()
            shutil.copy2(binary,install/'rook')
            shutil.copy2(args.previous_worker,install/'rook-worker')
            mixed=McpClient([str(install/'rook'),'mcp'])
            try:
                mixed.initialize()
                session=json.loads(mixed.tool('rook_session_create'))['session']
                reply=mixed.call('tools/call',{'name':'rook_load','arguments':{'session':session,'html':'<p>owned</p>'}})['result']
                require(reply.get('isError') and 'invalid worker bootstrap frame' in json.dumps(reply),reply)
                rows.append(dict(name='previous-worker-rejected-before-acknowledgement',correct=True))
            finally:
                mixed.close()
                cleanup.append(dict(name='mixed-pair',natural_exit=mixed.proc.returncode==0,returncode=mixed.proc.returncode))
            require(cleanup[-1]['natural_exit'],'Mixed pair MCP client cleanup')
    except Exception as e:report['fatal_error']=str(e);raise
    finally:
        temporary.cleanup()
        report['inputs_unchanged']=pins()==before;out=R/args.output;out.parent.mkdir(parents=True,exist_ok=True);out.write_text(json.dumps(report,indent=2)+'\n')
    require(report['inputs_unchanged'],'Bootstrap inputs changed')
    print(f'{len(rows)} native barrier and managed startup checks passed')
if __name__=='__main__':main()
