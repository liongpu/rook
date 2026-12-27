#!/usr/bin/env python3
"""Check the measured macOS broker's dependency closure; TLS tests run in Cargo."""
import sys
sys.dont_write_bytecode=True
import argparse,datetime,hashlib,json,platform,subprocess
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def run(argv):return subprocess.check_output(argv,cwd=R,text=True,stderr=subprocess.STDOUT,timeout=60)
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook',type=Path)
    parser.add_argument('--heap-sandbox',action='store_true')
    parser.add_argument('--output',type=Path,default=R/'reports/latest/transport-tls.json')
    args=parser.parse_args();binary=args.rook.resolve();worker=binary.with_name('rook-worker')
    require(platform.system()=='Darwin','This executable linkage gate measures macOS only')
    verification=run(['python3','-O','scripts/verify_reqwest.py','--check'])
    graph=run(['sh','scripts/cargo.sh','tree','-p','rook-net','--edges','features','--locked','--offline'])
    require('rustls-preconfigured' in graph and not any(x in graph for x in ['rustls-platform-verifier','rustls-native-certs','native-tls','security-framework','core-foundation']),'Native transport feature graph drift')
    links={p.name:run(['/usr/bin/otool','-L',str(p)]).splitlines()[1:] for p in [binary,worker]}
    system={'/usr/lib/libSystem.B.dylib'}
    # The worker's direct libc dependency provides the macOS resource and
    # signal calls. That crate also links the SDK's system libiconv.
    worker_links=system | {'/usr/lib/libc++.1.dylib', '/usr/lib/libiconv.2.dylib'}
    if args.heap_sandbox:
        worker_links |= {
            '/usr/lib/libobjc.A.dylib',
            '/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation',
            '/System/Library/Frameworks/Security.framework/Versions/A/Security',
        }
        require(json.loads(run([str(binary),'sandbox-check'])).get('v8_heap_sandbox_enforced') is True,
                'Expected strict V8 worker')
    expected={'rook':system | {'/usr/lib/libiconv.2.dylib'},'rook-worker':worker_links}
    for name,lines in links.items():
        require({line.strip().split(' (')[0] for line in lines}==expected[name],'Unexpected executable linkage '+name)
    for fixture in (R/'crates/rook-net/data/tls-fixture').iterdir():
        require(all(fixture.read_bytes() not in p.read_bytes() for p in [binary,worker]),'Owned TLS fixture embedded in release executable')
    paths=[Path(__file__),R/'scripts/verify_reqwest.py',R/'build/reqwest-source.json',R/'build/tls-fixtures.json',R/'Cargo.toml',R/'Cargo.lock',R/'crates/rook-net/Cargo.toml',R/'crates/rook-net/src/lib.rs',R/'crates/rook-net/src/tls_gate.rs']+sorted(p for p in (R/'vendor').rglob('*') if p.is_file())+sorted((R/'crates/rook-net/data/tls-fixture').iterdir())
    report=dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='macOS executable linkage and resolved dependency/source closure; certificate behavior and the navigation timeout split are separately required by native Cargo gates, not inferred from these libraries',correct=True,input_sha256={str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},executables_sha256={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in [binary,worker]},offline_verification=verification.strip(),resolved_feature_graph=graph,executable_libraries=links,upstream=json.loads((R/'build/reqwest-source.json').read_text()),required_native_gates=['tls_gate::missing_or_unknown_tls_configuration_fails_closed_even_with_dangerous_options','tls_gate::preconfigured_tls_enforces_trust_hostname_and_expiry_before_http','tls_gate::top_level_navigation_can_finish_a_delayed_tls_handshake'],certificate_cases=['valid TLS1.3','valid TLS1.2','untrusted root','wrong IP SAN','expired'],limits=['No cross-platform build or linkage proof. No independent security audit or sustained fuzz proof. This closure does not establish a CPU/RSS improvement; formal whole-tree samples remain authoritative.','Public test fixture key is compiled only under cfg(test). Production broker Mozilla roots and preconfigured Rustls transport are unchanged. The local three-file Reqwest patch needs maintenance with every upstream update.'])
    report['heap_sandbox']=args.heap_sandbox
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n');print('Pinned transport closure and macOS broker/worker linkage passed')
if __name__=='__main__':main()
