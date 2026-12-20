#!/usr/bin/env python3
"""Offline source, feature and TLS-fixture closure verification, including -O."""
import sys
sys.dont_write_bytecode=True
import hashlib,json,tomllib
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def sha(data):return hashlib.sha256(data).hexdigest()
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_reqwest.py --check')
    m=json.loads((R/'build/reqwest-source.json').read_text());directory=R/m['path'];original=R/'vendor/upstream-reqwest-0.13.5'
    require((m['version'],m['archive_sha256'],m['vcs']['git']['sha1'])==('0.13.5','16a1cfa75cc186dd73d5818e510e042e40927bccc9c236b061cea97e1eb08029','de55373434f07f42926599dbb5a88550d8e55112'),'Reqwest upstream pin drift')
    require(len(m['files'])==47 and {str(p.relative_to(directory)) for p in directory.rglob('*') if p.is_file()}==set(m['files']),'Reqwest source inventory drift')
    patched={name for name,rec in m['files'].items() if rec['patched']}
    require(patched=={'Cargo.toml','src/async_impl/client.rs','src/lib.rs'} and {str(p.relative_to(original)) for p in original.rglob('*') if p.is_file()}==patched,'Reqwest patch scope drift')
    for name,rec in m['files'].items():
        data=(directory/name).read_bytes();require(len(data)==rec['bytes_after'] and sha(data)==rec['sha256'],'Reqwest source drift '+name)
        upstream=(original/name).read_bytes() if name in patched else data
        require(len(upstream)==rec['bytes'] and sha(upstream)==rec['upstream_sha256'],'Reqwest upstream copy drift '+name)
    # Reconstruct the entire allowed patch; the BuiltRustls connector and all
    # HTTP/body/certificate-validation implementation bytes remain upstream.
    text=(original/'Cargo.toml').read_text();marker='rustls-no-provider = ['
    text=text.replace(marker,'# Rook: require caller-supplied Rustls configuration; no default platform verifier.\nrustls-preconfigured = ["__rustls"]\n'+marker,1)
    require(text==(directory/'Cargo.toml').read_text(),'Reqwest feature patch drift')
    text=(original/'src/async_impl/client.rs').read_text();start='                TlsBackend::Rustls => {\n';end='                }\n                #[cfg(any(feature = "__native-tls", feature = "__rustls",))]\n                TlsBackend::UnknownPreconfigured'
    require(text.count(start)==1 and text.count(end)==1,'Reqwest TLS branch boundaries')
    text=text.replace(start,start+'                    // Rook: fail closed without an explicit caller-owned TLS config.\n                    #[cfg(feature = "rustls-preconfigured")]\n                    {\n                        return Err(crate::error::builder("Rook requires a preconfigured TLS backend"));\n                    }\n                    #[cfg(not(feature = "rustls-preconfigured"))]\n                    {\n',1)
    text=text.replace(end,'                    }\n'+end,1).replace('fn default_rustls_crypto_provider()','#[cfg(not(feature = "rustls-preconfigured"))]\nfn default_rustls_crypto_provider()',1)
    require(text==(directory/'src/async_impl/client.rs').read_text(),'Reqwest transport patch drift')
    text=(original/'src/lib.rs').read_text().replace('    pub mod tls;','    // Caller-supplied configurations intentionally leave generic TLS option helpers unused.\n    #[cfg_attr(feature = "rustls-preconfigured", allow(dead_code))]\n    pub mod tls;',1)
    require(text==(directory/'src/lib.rs').read_text(),'Reqwest scoped lint patch drift')
    workspace=tomllib.loads((R/'Cargo.toml').read_text());dep=tomllib.loads((R/'crates/rook-net/Cargo.toml').read_text())['dependencies']['reqwest']
    require(workspace['patch']['crates-io']['reqwest']=={'path':m['path']} and {m['path'],'vendor/upstream-reqwest-0.13.5'}<=set(workspace['workspace']['exclude']),'Reqwest path override drift')
    require(dep=={'version':'=0.13.5','default-features':False,'features':['rustls-preconfigured','gzip']},'Reqwest active feature drift')
    lock=tomllib.loads((R/'Cargo.lock').read_text())['package'];req=[p for p in lock if p['name']=='reqwest']
    require(len(req)==1 and req[0]['version']=='0.13.5' and 'source' not in req[0] and 'checksum' not in req[0],'Reqwest lock override drift')
    require(not ({'rustls-platform-verifier','rustls-native-certs','native-tls','security-framework','core-foundation'} & {p['name'] for p in lock}),'Unused platform TLS closure reintroduced')
    for pin in m['production_broker_sections']:
        source=(R/pin.get('path','crates/rook-net/src/lib.rs')).read_text();start=source.index(pin['start']);end=source.index(pin['end'],start)
        require(sha(source[start:end].encode())==pin['sha256'],'Production TLS/policy section changed')
    source=(R/'crates/rook-net/src/lib.rs').read_text();require('#[cfg(test)]\nmod tls_gate;' in source and 'tls-fixture/' not in source,'TLS test-only inclusion drift')
    fixture=json.loads((R/'build/tls-fixtures.json').read_text());require(len(fixture['files'])==5,'TLS fixture inventory')
    require({str(p.relative_to(R)) for p in (R/'crates/rook-net/data/tls-fixture').iterdir()}==set(fixture['files']),'TLS fixture closure')
    for name,rec in fixture['files'].items():
        data=(R/name).read_bytes();require(len(data)==rec['bytes'] and sha(data)==rec['sha256'],'TLS fixture pin drift')
    print('Reqwest 0.13.5: 47 pinned source files, exact 3-file patch, broker TLS/policy pins and 5 owned TLS fixtures verified')
if __name__=='__main__':main()
