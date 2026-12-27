#!/usr/bin/env python3
"""Exercise signed preview upgrades and rejection cases through owned HTTPS."""

import argparse
from datetime import datetime, timedelta, timezone
import hashlib
from http.server import BaseHTTPRequestHandler, SimpleHTTPRequestHandler, ThreadingHTTPServer
from ipaddress import ip_address
import json
from pathlib import Path
import shutil
import ssl
import subprocess
import sys
from tempfile import TemporaryDirectory
import threading
from unittest.mock import patch

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID
from securesystemslib.signer import CryptoSigner
from tuf.api.metadata import MetaFile, Metadata, Snapshot, Timestamp

sys.dont_write_bytecode = True
from mcp_client import McpClient
from package_macos import ROOT, WORKER_HEAP_GATE, fingerprint
from publish_macos_preview import new_root, publish, signed_bytes
import update_macos_preview as updater


def certificate(base):
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, 'Rook owned preview HTTPS')])
    now = datetime.now(timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(key.public_key())
            .serial_number(x509.random_serial_number()).not_valid_before(now-timedelta(minutes=2))
            .not_valid_after(now+timedelta(hours=2))
            .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
            .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ip_address('127.0.0.1'))]), critical=False)
            .sign(key, hashes.SHA256()))
    key_path = base/'tls-key.pem'
    cert_path = base/'tls-cert.pem'
    key_path.write_bytes(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
                                          serialization.NoEncryption()))
    key_path.chmod(0o600)
    cert_path.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    return cert_path, key_path


def resequence_release(output, original, signed_root, keys, upstream, metadata_version, release_sequence):
    # Advance trusted repository metadata independently of the app generation.
    now = datetime.now(timezone.utc)
    source = original/'metadata'
    shutil.copytree(original, output)
    metadata = output/'metadata'
    signed = Metadata.from_file(str(source/f'{upstream}.targets.json')).signed
    signed.version = metadata_version
    signed.targets[updater.TARGET].custom['sequence'] = release_sequence
    targets = signed_bytes(signed_root, keys, 'targets', signed)
    snapshot = signed_bytes(signed_root, keys, 'snapshot', Snapshot(
        version=metadata_version, expires=now+timedelta(hours=1),
        meta={'targets.json': MetaFile.from_data(metadata_version, targets, ['sha256'])},
    ))
    timestamp = signed_bytes(signed_root, keys, 'timestamp', Timestamp(
        version=metadata_version, expires=now+timedelta(hours=1),
        snapshot_meta=MetaFile.from_data(metadata_version, snapshot, ['sha256']),
    ))
    (metadata/f'{metadata_version}.targets.json').write_bytes(targets)
    (metadata/f'{metadata_version}.snapshot.json').write_bytes(snapshot)
    (metadata/'timestamp.json').write_bytes(timestamp)


def rotation_mirrors(temp, mirrors, old_root, old_keys, archive, checksum, weaker=None):
    keys = temp/'rotated-keys'
    fresh = new_root(keys)
    rootfile = Path(fresh['trusted_root'])
    signed = Metadata.from_file(str(rootfile))
    signed.signed.version = old_root.signed.version + 1
    new_key = CryptoSigner.from_priv_key_uri(f"file2:{keys/'root.pem'}",
                                             signed.signed.keys[signed.signed.roles['root'].keyids[0]])
    old_key = CryptoSigner.from_priv_key_uri(f"file2:{old_keys/'root.pem'}",
                                             old_root.signed.keys[old_root.signed.roles['root'].keyids[0]])
    signed.sign(new_key)
    only_new = signed.to_bytes()
    signed.sign(old_key, append=True)
    rootfile.write_bytes(signed.to_bytes())
    valid = mirrors/'rotated'
    publish(archive, checksum, 5, keys, rootfile, valid)
    invalid = mirrors/'rotation-without-old-signature'
    shutil.copytree(valid, invalid)
    (invalid/'metadata/2.root.json').write_bytes(only_new)
    publish(archive, checksum, 6, old_keys, old_keys/'root.json', mirrors/'previous-roles')
    if weaker is not None:
        older_archive, older_checksum = weaker
        publish(older_archive, older_checksum, 7, keys, rootfile, mirrors/'weaker-runtime')


class Page(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        body = b'''<!doctype html><title>Updated Rook</title><p id="status">Ready</p>
        <button id="go" onclick="document.getElementById('status').textContent='Updated'">Run</button>
        <div style="height:1800px"></div>'''
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise_installed(bundle, history_scroll=False):
    broker = bundle/'Contents/MacOS/rook'
    sandbox = subprocess.run([broker, 'sandbox-check'], check=True, capture_output=True, text=True, timeout=10)
    gates = json.loads(sandbox.stdout)
    restored_y = None
    with ThreadingHTTPServer(('127.0.0.1', 0), Page) as page:
        thread = threading.Thread(target=page.serve_forever, daemon=True)
        thread.start()
        origin = f'http://127.0.0.1:{page.server_port}'
        client = McpClient([str(broker), 'mcp', '--allow-loopback-origin', origin])
        try:
            client.initialize()
            session = json.loads(client.tool('rook_session_create'))['session']
            report = json.loads(client.tool('rook_navigate', {'session': session, 'url': origin+'/'}))
            ref = next(node['ref'] for node in report['page']['snapshot']['nodes'] if node['attributes'].get('id')=='go')
            client.tool('rook_click', {'session': session, 'ref': ref})
            actual = json.loads(client.tool('rook_extract', {'session': session, 'selector':'#status'}))['page']['result']
            if history_scroll:
                client.tool('rook_scroll', {'session':session,'x':0,'y':320})
                client.tool('rook_navigate', {'session':session,'url':origin+'/next'})
                returned = json.loads(client.tool('rook_history', {'session':session,'delta':-1,'capture_snapshot':False}))
                assert returned['page']['url'] == origin+'/' and returned['history']['index'] == 0
                offset = json.loads(client.tool('rook_evaluate', {'session':session,'source':'scrollY','capture_snapshot':False}))
                restored_y = json.loads(offset['page']['result'])
            client.tool('rook_session_close', {'session': session})
        finally:
            client.close()
            page.shutdown()
            thread.join()
    return {'sandbox': gates, 'extracted_after_click': json.loads(actual), 'restored_scroll_y': restored_y}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--old', type=Path, required=True)
    parser.add_argument('--new', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--history-scroll', action='store_true', help='Require the activated bundle to restore root scrolling')
    parser.add_argument('--form-selectors', action='store_true', help='Exercise native form actions on the activated bundle')
    parser.add_argument('--worker-rust-heap', action='store_true', help='Exercise the upgrade to the worker Rust heap gate')
    parser.add_argument('--weaker', type=Path, help='Preview without the Rust heap gate, when the upgrade baseline already requires it')
    args = parser.parse_args()
    if args.weaker and not args.worker_rust_heap:
        parser.error('--weaker requires --worker-rust-heap')
    old, new = args.old.resolve(), args.new.resolve()
    old_file, new_file = fingerprint(old), fingerprint(new)
    assert old_file != new_file
    rows, requests = [], []

    def check(name, condition, **facts):
        rows.append(dict(name=name, correct=bool(condition), **facts))
        if not condition:
            raise AssertionError(rows[-1])
        print(name+' passed', flush=True)

    with TemporaryDirectory(prefix='rook-tuf-https-') as directory:
        temp = Path(directory)
        fixture = temp/'runtime-probe.app'
        program = fixture/'Contents/MacOS/rook'
        program.parent.mkdir(parents=True)
        for name, script, failure in (
            ('missing-gates', "printf '{}'", 'did not pass the strict runtime gates'),
            ('large-report', '/usr/bin/head -c 20000 /dev/zero', 'report exceeds its size limit'),
            ('deadline', '/bin/sleep 5', 'timed out'),
        ):
            program.write_text('#!/bin/sh\n'+script+'\n')
            program.chmod(0o700)
            try:
                updater.verify_runtime(fixture, temp/f'runtime-{name}', timeout=.3 if name == 'deadline' else 5)
            except ValueError as error:
                check('candidate-runtime-'+name, failure in str(error), error=str(error))
            else:
                check('candidate-runtime-'+name, False)
        if args.worker_rust_heap:
            base_report = json.dumps(dict.fromkeys(updater.GATES, True))
            program.write_text(f"#!/bin/sh\nprintf '%s' '{base_report}'\n")
            try:
                updater.verify_runtime(fixture, temp/'runtime-baseline-profile',
                                       required=(*updater.GATES, WORKER_HEAP_GATE))
            except ValueError as error:
                check('candidate-must-demonstrate-its-declared-heap-gate',
                      'did not pass the strict runtime gates' in str(error))
            else:
                check('candidate-must-demonstrate-its-declared-heap-gate', False)
        program.write_text("#!/bin/sh\nprintf '{}'\n")
        with patch.object(updater.os, 'killpg', side_effect=PermissionError('fixture exited process group')):
            try:
                updater.verify_runtime(fixture, temp/'runtime-exited-group')
            except ValueError as error:
                check('candidate-exited-process-group-preserves-check-result',
                      'did not pass the strict runtime gates' in str(error), error=str(error))
            else:
                check('candidate-exited-process-group-preserves-check-result', False)
        keys = temp/'private-keys'
        trust = new_root(keys)
        root_file = Path(trust['trusted_root'])
        root = Metadata.from_file(str(root_file))
        mirrors = temp/'public-mirrors'
        one = mirrors/'first'
        two = mirrors/'second'
        publish(old, old_file['sha256'], 1, keys, root_file, one)
        publish(new, new_file['sha256'], 2, keys, root_file, two)
        rogue = temp/'rogue-keys'
        untrusted = new_root(rogue)
        publish(new, new_file['sha256'], 2, rogue, Path(untrusted['trusted_root']), mirrors/'wrong-key')
        publish(new, new_file['sha256'], 2, keys, root_file, mirrors/'expired', now=datetime.now(timezone.utc)-timedelta(days=2))
        resequence_release(mirrors/'stale-release', two, root, keys, 2, 3, 1)
        resequence_release(mirrors/'reused-sequence', one, root, keys, 1, 4, 2)
        weaker = None
        if args.worker_rust_heap:
            weaker_path = args.weaker.resolve(strict=True) if args.weaker else old
            weaker = (weaker_path, fingerprint(weaker_path)['sha256'])
        rotation_mirrors(temp, mirrors, root, keys, new, new_file['sha256'], weaker)
        corrupt = mirrors/'corrupt'
        shutil.copytree(two, corrupt)
        archive = next((corrupt/'targets').iterdir())
        with archive.open('r+b') as stream:
            stream.seek(1024)
            byte = stream.read(1)
            stream.seek(1024)
            stream.write(bytes([byte[0]^1]))
        assert archive.stat().st_size == new_file['bytes']
        cert, tls_key = certificate(temp)

        class Repository(SimpleHTTPRequestHandler):
            def __init__(self, *args, **kwargs):
                super().__init__(*args, directory=str(mirrors), **kwargs)

            def log_message(self, *_):
                pass

            def do_GET(self):
                requests.append(self.path)
                if self.path.startswith('/redirect/'):
                    self.send_response(302)
                    self.send_header('Location', self.path.replace('/redirect/', '/second/', 1))
                    self.end_headers()
                else:
                    super().do_GET()

        with ThreadingHTTPServer(('127.0.0.1', 0), Repository) as server:
            ssl_context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ssl_context.load_cert_chain(cert, tls_key)
            server.socket = ssl_context.wrap_socket(server.socket, server_side=True)
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            base = f'https://127.0.0.1:{server.server_port}'
            state = temp/'installed'

            def command(*parts):
                return subprocess.run([sys.executable, '-B', ROOT/'scripts/update_macos_preview.py', *parts],
                                      capture_output=True, text=True, timeout=90)

            def update(mirror, tls=True):
                return command('apply','--state',state,'--repository',f'{base}/{mirror}',
                               *(['--ca-file',cert] if tls else []))

            def expect_rejection(name, result, match):
                detail = result.stderr.strip()
                check(name, result.returncode != 0 and match.lower() in detail.lower(), error=detail)

            def confirmed(result):
                if result.returncode != 0:
                    raise RuntimeError(result.stderr)
                return json.loads(result.stdout)

            def active_worker():
                return fingerprint(state/'current/Rook.app/Contents/MacOS/rook-worker')

            try:
                wrong_pin = '0'*64 if trust['root_sha256'] != '0'*64 else '1'*64
                result = command('init','--state',state,'--trusted-root',root_file,'--root-sha256',wrong_pin)
                expect_rejection('incorrect-root-pin',result,'SHA-256 mismatch')
                check('failed-bootstrap-leaves-no-installation',not state.exists())
                confirmed(command('init','--state',state,'--trusted-root',root_file,'--root-sha256',trust['root_sha256']))
                expect_rejection('untrusted-https-certificate',update('first',tls=False),'CERTIFICATE_VERIFY_FAILED')
                start = confirmed(update('first'))
                check('initial-verified-install',start['outcome']=='installed' and start['release']['sequence']==1
                      and start['sandbox_checks']>=len(updater.GATES), sandbox_checks=start['sandbox_checks'])
                old_worker = active_worker()
                old_pointer = (state/'current').readlink()
                with updater.state_lock(state):
                    expect_rejection('simultaneous-updater',update('second'),'already using')
                expect_rejection('http-redirect-is-not-followed',update('redirect'),'HTTP 302')
                expect_rejection('metadata-with-wrong-signing-key',update('wrong-key'),'signed')
                expect_rejection('expired-valid-timestamp',update('expired'),'expired')
                expect_rejection('modified-target-with-original-length',update('corrupt'),'hash')
                check('rejections-preserve-the-active-bundle',(state/'current').readlink()==old_pointer and active_worker()==old_worker)

                verify_runtime = updater.verify_runtime
                def unhealthy(candidate, _scratch, *, required):
                    assert fingerprint(candidate/'Contents/MacOS/rook-worker') != old_worker
                    if args.worker_rust_heap:
                        assert WORKER_HEAP_GATE in required
                    raise ValueError('checkpoint rejected candidate runtime')
                try:
                    updater.verify_runtime = unhealthy
                    try:
                        updater.apply(state, base+'/second', cert)
                    except ValueError as error:
                        check('runtime-rejection-before-activation', str(error)=='checkpoint rejected candidate runtime'
                              and (state/'current').readlink()==old_pointer and active_worker()==old_worker
                              and len(list((state/'releases').iterdir()))==1)
                    else:
                        check('runtime-rejection-before-activation', False)
                finally:
                    updater.verify_runtime = verify_runtime

                activate = updater.activate
                def interrupted(*_args):
                    raise OSError('checkpoint before activation')
                try:
                    updater.activate = interrupted
                    try:
                        updater.apply(state, base+'/second', cert)
                    except OSError as error:
                        check('interruption-before-activation', str(error)=='checkpoint before activation'
                              and (state/'current').readlink()==old_pointer and active_worker()==old_worker)
                    else:
                        check('interruption-before-activation', False)
                finally:
                    updater.activate = activate

                installed = confirmed(update('second'))
                new_worker = active_worker()
                check('verified-upgrade-activates-the-new-binary',installed['outcome']=='installed'
                      and installed['release']['sequence']==2 and old_worker!=new_worker
                      and installed['sandbox_checks']>=len(updater.GATES),
                      old_worker=old_worker, new_worker=new_worker, sandbox_checks=installed['sandbox_checks'])
                same = confirmed(update('second'))
                check('retry-is-idempotent',same['outcome']=='already-current' and same['bundle']==installed['bundle'])
                expect_rejection('signed-application-rollback-with-fresh-tuf-metadata',update('stale-release'),'roll back')
                expect_rejection('same-release-number-with-different-signed-archive',update('reused-sequence'),'reused for different content')
                expect_rejection('replayed-tuf-timestamp-after-restart',update('first'),'version')
                check('rollback-rejections-preserve-the-new-preview',active_worker()==new_worker)
                check('both-verified-release-directories-remain',len(list((state/'releases').iterdir()))==2)
                expect_rejection('rotation-requires-the-old-root-signature',update('rotation-without-old-signature'),'signed')
                check('rejected-root-rotation-keeps-current-release',active_worker()==new_worker)
                rotated = confirmed(update('rotated'))
                current_root = Metadata.from_file(str(state/'metadata'/'root.json'))
                check('dual-signed-root-rotation',rotated['release']['sequence']==5 and current_root.signed.version==2)
                expect_rejection('previous-roles-cannot-sign-after-rotation',update('previous-roles'),'signed')
                check('rotated-release-keeps-verified-worker',active_worker()==new_worker)
                if args.worker_rust_heap:
                    rotated_pointer = (state/'current').readlink()
                    check('installed-release-record-retains-its-heap-gate',
                          WORKER_HEAP_GATE in updater.active_release(state)[1]['runtime_gates'])
                    expect_rejection('newer-signed-release-cannot-drop-the-heap-gate',
                                     update('weaker-runtime'), 'weaken the installed runtime gates')
                    check('weaker-release-preserves-the-activated-bundle',
                          (state/'current').readlink()==rotated_pointer and active_worker()==new_worker)
                actual = exercise_installed(Path(rotated['bundle']), args.history_scroll)
                check('activated-broker-passes-sandbox-and-mcp',all(actual['sandbox'].values())
                      and actual['sandbox']['v8_heap_sandbox_enforced'] and actual['extracted_after_click']==['Updated'],
                      actual=actual)
                if args.worker_rust_heap:
                    check('activated-worker-passes-the-rust-heap-gate', actual['sandbox'].get(WORKER_HEAP_GATE) is True)
                if args.history_scroll:
                    check('activated-preview-restores-root-scroll',actual['restored_scroll_y']==320,
                          actual=actual['restored_scroll_y'])
                if args.form_selectors:
                    from check_form_selectors import run_fixture
                    form = {}
                    run_fixture(Path(rotated['bundle'])/'Contents/MacOS/rook', 'rook', form)
                    check('activated-preview-form-state-and-native-actions', True, actual=form)
            finally:
                server.shutdown()
                thread.join()

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({'scope':'Actual preview archives, TUF Ed25519 metadata and owned HTTPS. '
                                              'The fixture certificate and role keys were temporary.',
                                      'baseline_archive': old_file, 'candidate_archive':new_file,
                                      'requests':requests, 'results':rows},indent=2)+'\n')
    print(f'{len(rows)} authenticated preview update checks passed')


if __name__=='__main__':
    main()
