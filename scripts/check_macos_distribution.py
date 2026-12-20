#!/usr/bin/env python3
"""Check macOS release trust and the existing preview with one retained Rook pair."""
import argparse
from contextlib import contextmanager
from dataclasses import asdict
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import ssl
import subprocess
import sys
from tempfile import TemporaryDirectory
import threading
from types import SimpleNamespace
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from check_macos_preview_update import certificate, exercise_installed
import package_macos as package
import publish_macos_preview as publisher
import update_macos_preview as updater

POLICY = package.Distribution('TESTTEAM42', 'org.example.rook')
OTHER = package.Distribution('OTHERTEAM1', 'org.example.rook')


@contextmanager
def serve(directory, ca, key, requests):
    class Repository(SimpleHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append(self.path)
            super().do_GET()

    with ThreadingHTTPServer(('127.0.0.1', 0), partial(Repository, directory=directory)) as server:
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(ca, key)
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f'https://127.0.0.1:{server.server_port}'
        finally:
            server.shutdown()
            thread.join()


def check(label, condition, results):
    if not condition:
        raise RuntimeError(label)
    results.append(label)


def reject(label, action, detail, results):
    try:
        action()
    except ValueError as error:
        check(label, detail in str(error), results)
    else:
        raise RuntimeError(label)


def check_release_commands(work, broker, results):
    for identifier in (POLICY.bundle_id, POLICY.bundle_id+'.worker'):
        package.run('/usr/bin/csreq', '-r', POLICY.requirement(identifier), '-b', work/(identifier+'.csreq'))
    results.append('Both Developer ID requirements compile with Apple csreq')
    rejected = subprocess.run(
        ['/usr/bin/codesign', '--verify', '--strict', '-R', POLICY.requirement(POLICY.bundle_id), broker],
        capture_output=True, text=True, timeout=15,
    )
    check('Apple codesign rejects the retained unsigned-for-distribution executable',
          rejected.returncode != 0 and 'code failed to satisfy specified code requirement' in rejected.stderr, results)

    identity = 'A' * 40
    keychain = f'  1) {identity} "Developer ID Application: Test ({POLICY.team_id})"\n'
    with patch.object(package, 'run', return_value=SimpleNamespace(stdout=keychain.encode())):
        opts = package.signing_arguments(POLICY, identity, 'staging', work)
        check('Production uses the selected identity and secure timestamp', opts == ['--sign', identity, '--timestamp'], results)
        reject('Wrong Developer ID team is rejected', lambda: package.signing_arguments(OTHER, identity, 'staging', work),
               'No matching Developer ID Application', results)
    reject('Production cannot omit dependency notices',
           lambda: package.signing_arguments(POLICY, identity, 'staging', None), 'require verified dependency notices', results)
    reject('Preview cannot take a signing profile',
           lambda: package.signing_arguments(None, identity, 'staging', work), 'production Team ID', results)

    zip_path = work/'test-submission.zip'
    bundle = work/'test.app'
    bundle.mkdir()
    (bundle/'test.txt').write_text('Notary command fixture')
    receipt = {'id': '44444444-1111-2222-3333-444444444444', 'status': 'Accepted'}
    with patch.object(package, 'run', return_value=SimpleNamespace(stdout=json.dumps(receipt).encode())) as run:
        check('Accepted receipt is required before stapling', package.notarize(bundle, zip_path, 'staging') == receipt
              and run.call_args_list[0].args[:3] == ('/usr/bin/xcrun', 'notarytool', 'submit')
              and run.call_args_list[-1].args == ('/usr/bin/xcrun', 'stapler', 'staple', bundle)
              and not zip_path.exists(), results)
    receipt['status'] = 'Invalid'
    with patch.object(package, 'run', return_value=SimpleNamespace(stdout=json.dumps(receipt).encode())) as run:
        reject('Rejected submission stops before stapling', lambda: package.notarize(bundle, zip_path, 'staging'),
               'did not accept notarization', results)
        check('No stapling command after rejected submission', run.call_count == 1, results)


def check_preview_interruption(state, url, ca, results):
    sync_path = updater.sync_path

    def sync_failure(path, *, directory=False):
        if path.name == 'release.json':
            raise OSError('preview release sync interrupted')
        sync_path(path, directory=directory)

    with patch.object(updater, 'sync_path', side_effect=sync_failure):
        try:
            updater.apply(state, url, ca)
        except OSError as error:
            check('File sync failure leaves the installation uncommitted',
                  str(error) == 'preview release sync interrupted'
                  and not (state/'current').exists() and not list((state/'releases').iterdir()), results)
        else:
            raise RuntimeError('Updater activated without synchronizing the release record')

    interrupt = """
import os
from pathlib import Path
import sys
sys.path.insert(0, str(Path('scripts').resolve()))
import update_macos_preview as updater
updater.activate = lambda *args: os._exit(81)
updater.apply(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
"""
    result = subprocess.run([sys.executable, '-B', '-c', interrupt, state, url, ca],
                            capture_output=True, text=True, timeout=90)
    releases = state/'releases'
    partial = list(releases.glob('.install-*'))
    staged = [entry for entry in releases.iterdir() if updater.RELEASE.fullmatch(entry.name)]
    check('A real process exit before activation leaves a verified release and no current pointer',
          result.returncode == 81 and len(partial) == len(staged) == 1 and not (state/'current').exists(), results)

    sentinel = state.parent/'outside-staging'
    sentinel.mkdir()
    link = releases/'.install-unmanaged'
    link.symlink_to(sentinel)
    installed = updater.apply(state, url, ca)
    check('Retry clears the abandoned stage and activates the verified release',
          installed['outcome'] == 'installed' and Path(installed['bundle']).parent == staged[0]
          and not partial[0].exists() and link.is_symlink() and sentinel.is_dir(), results)
    return installed


def check_production_update(work, keys, root, root_digest, ca, tls_key, results):
    """Use real TUF and HTTPS with a test double for Apple verification and runtime only."""
    requests = []
    state = work/'production-upgrade'
    updater.initialize(state, root, root_digest, distribution=POLICY)

    def verify_fixture(bundle, distribution):
        generation = (bundle/'Contents/fixture.txt').read_text()
        result = {'provenance': {'version': f'0.0.{generation}', 'source_commit': generation*40,
                                 'runtime_gates': list(package.KNOWN_GATES)},
                  'executables': {'fixture': generation}}
        return result

    def publish_fixture(generation, distribution):
        archive = work/f'fixture-{generation}.zip'
        fixture = ZipInfo('Rook.app/Contents/fixture.txt')
        fixture.create_system = 3
        fixture.external_attr = 0o100644 << 16
        with ZipFile(archive, 'x') as stream:
            stream.writestr(fixture, str(generation), compress_type=ZIP_DEFLATED)
        repo = work/f'production-{generation}'
        publisher.publish(archive, package.fingerprint(archive)['sha256'], generation, keys, root, repo,
                          distribution=distribution)
        archive.unlink()
        return repo

    with patch.object(publisher, 'verify_bundle', side_effect=verify_fixture), \
            patch.object(updater, 'verify_bundle', side_effect=verify_fixture), \
            patch.object(updater, 'verify_runtime', return_value=len(package.KNOWN_GATES)):
        first = publish_fixture(1, POLICY)
        second = publish_fixture(2, POLICY)
        wrong = publish_fixture(3, OTHER)
        unverified = publish_fixture(4, POLICY)
        for release, repo in enumerate((first, second), start=1):
            with serve(repo, ca, tls_key, requests) as url:
                if release == 2:
                    sync_path = updater.sync_path

                    def fail_after_commit(path, *, directory=False):
                        if path == state:
                            raise OSError('fixture state directory sync interrupted')
                        sync_path(path, directory=directory)

                    with patch.object(updater, 'sync_path', side_effect=fail_after_commit):
                        try:
                            updater.apply(state, url, ca)
                        except OSError as error:
                            check('Post-activation sync failure leaves a complete current release',
                                  str(error) == 'fixture state directory sync interrupted'
                                  and updater.active_release(state)[1]['release']['sequence'] == release, results)
                        else:
                            raise RuntimeError('Updater hid the state sync failure')
                    response = updater.apply(state, url, ca)
                    outcome = 'already-current'
                else:
                    response = updater.apply(state, url, ca)
                    outcome = 'installed'
                check(f'Production sequence {release} activates with verification simulated',
                      response['outcome'] == outcome and response['release']['sequence'] == release
                      and response['release']['distribution'] == asdict(POLICY), results)
                again = updater.apply(state, url, ca)
                check(f'Production sequence {release} is idempotent', again['outcome'] == 'already-current', results)
        before = (state/'current').readlink()
        with serve(wrong, ca, tls_key, requests) as url:
            requests.clear()
            reject('Signed production metadata for another team is rejected before download',
                   lambda: updater.apply(state, url, ca), 'differs from the pinned distribution', results)
            check('Wrong-team metadata leaves current and target downloads untouched', (state/'current').readlink() == before
                  and not any(path.startswith('/targets/') for path in requests), results)
        with serve(unverified, ca, tls_key, requests) as url, \
                patch.object(updater, 'verify_bundle', side_effect=ValueError('Unverified notarization ticket')):
            reject('Candidate rejected by the notarization verifier does not activate',
                   lambda: updater.apply(state, url, ca), 'Unverified notarization ticket', results)
            check('Rejected candidate preserves the installed release and cleans staging',
                  (state/'current').readlink() == before and not list((state/'releases').glob('.install-*')), results)
        (state/'distribution.json').unlink()
        with serve(second, ca, tls_key, requests) as url:
            reject('Production state cannot fall back to preview when its policy is missing',
                   lambda: updater.apply(state, url, ca), 'Installed release differs from the pinned distribution', results)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--checkpoint', type=Path, required=True)
    parser.add_argument('--dependency-notices', type=Path,
                        help='Seal matching dependency notices into the local preview')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    broker = args.rook.resolve(strict=True)
    scripts = Path(__file__).resolve().parent
    paths = (broker, broker.with_name('rook-worker'), Path(__file__), scripts/'package_macos.py',
             scripts/'publish_macos_preview.py', scripts/'update_macos_preview.py')
    before = {path.name: package.fingerprint(path) for path in paths}
    results = []

    with TemporaryDirectory(prefix='rook-distribution-check-') as temp:
        work = Path(temp)
        check_release_commands(work, broker, results)
        archive = work/'preview.zip'
        built = package.build(broker, args.checkpoint, archive, args.dependency_notices)
        digest = built['archive']['sha256']
        verified = package.verify(archive, digest, args.checkpoint)
        check('Ad-hoc preview passes checkpoint verification', verified['provenance']['channel'] == 'local-preview'
              and verified['executables'] == built['executables'], results)
        reject('Ad-hoc archive is rejected by production verification',
               lambda: package.verify(archive, digest, args.checkpoint, distribution=POLICY),
               'Unexpected signing identity', results)

        keys = work/'keys'
        trust = publisher.new_root(keys)
        root = Path(trust['trusted_root'])
        reject('Publisher refuses a preview archive for the production channel',
               lambda: publisher.publish(archive, digest, 1, keys, root, work/'wrong', distribution=POLICY),
               'Unexpected signing identity', results)
        repository = work/'preview-repository'
        publisher.publish(archive, digest, 1, keys, root, repository)
        archive.unlink()
        ca, tls_key = certificate(work)
        request_paths = []
        with serve(repository, ca, tls_key, request_paths) as url:
            state = work/'preview-state'
            updater.initialize(state, root, trust['root_sha256'])
            installed = check_preview_interruption(state, url, ca, results)
            exercise = exercise_installed(Path(installed['bundle']), history_scroll=True)
            check('Exact preview installs over HTTPS and passes strict runtime, navigation, click and history',
                  installed['outcome'] == 'installed' and all(exercise['sandbox'].values())
                  and exercise['extracted_after_click'] == ['Updated'] and exercise['restored_scroll_y'] == 320, results)
            check('Preview reapplication is idempotent', updater.apply(state, url, ca)['outcome'] == 'already-current', results)
            release_state = work/'empty-production-state'
            updater.initialize(release_state, root, trust['root_sha256'], distribution=POLICY)
            request_paths.clear()
            reject('Production updater ignores a repository that only signs a preview target',
                   lambda: updater.apply(release_state, url, ca), 'no signed target for the configured macOS channel', results)
            check('Preview target cannot activate production state', not (release_state/'current').exists()
                  and not any(path.startswith('/targets/') for path in request_paths), results)
        check_production_update(work, keys, root, trust['root_sha256'], ca, tls_key, results)

    check('Source and retained executables unchanged', before == {path.name: package.fingerprint(path) for path in paths}, results)
    args.output.write_text(json.dumps({
        'scope': 'Real Apple requirement parser and one ad-hoc Rook preview. Owned HTTPS and real TUF. '
                 'Apple signing/notarization success and production runtime use test doubles.',
        'checks': results, 'passed': len(results), 'inputs': before,
    }, indent=2)+'\n')
    print(f'{len(results)} macOS distribution checks passed')


if __name__ == '__main__':
    main()
