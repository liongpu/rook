#!/usr/bin/env python3
"""Exercise a verified Rook preview after a macOS ZIP extraction."""

import argparse
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory
import zipfile

sys.dont_write_bytecode = True
from package_macos import APP, ROOT, fingerprint, unpack, verify, verify_bundle
from release_notices import verify_inventory


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--sha256', required=True)
    parser.add_argument('--checkpoint', type=Path)
    parser.add_argument('--history-scroll', action='store_true', help='Require installed history-scroll support')
    parser.add_argument('--form-selectors', action='store_true', help='Exercise installed native form actions')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    results = []

    def check(name, outcome):
        results.append({'name': name, 'correct': bool(outcome)})
        if not outcome:
            raise RuntimeError(name)

    def rejects(name, operation, expected):
        try:
            operation()
        except ValueError as error:
            results.append({'name': name, 'error': str(error), 'correct': expected in str(error)})
            if expected not in str(error):
                raise
        else:
            raise RuntimeError(f'{name} was accepted')

    verified = verify(archive, args.sha256, args.checkpoint)
    check('expected-archive-checksum-and-deep-seal', verified['archive']['sha256'] == args.sha256)
    bogus = ('0' if args.sha256[0] != '0' else '1') + args.sha256[1:]
    rejects('different-archive-digest', lambda: verify(archive, bogus), 'SHA-256 mismatch')

    with TemporaryDirectory(prefix='rook-preview-installed-') as directory:
        stage = Path(directory)
        if args.checkpoint is not None:
            checkpoint_dir = stage/'checkpoint-proof'
            checkpoint_dir.mkdir()
            changed = checkpoint_dir/'checkpoint.json'
            checkpoint_bytes = args.checkpoint.read_bytes()
            report = json.loads(checkpoint_bytes)
            if 'release_pair' in report:
                runtime = checkpoint_dir/'runtime.json'
                runtime_bytes = args.checkpoint.with_name(runtime.name).read_bytes()
                changed.write_bytes(checkpoint_bytes)
                runtime.write_bytes(runtime_bytes + b'\n')
                rejects('modified-runtime-evidence-fails-checkpoint-verification',
                        lambda: verify(archive, args.sha256, changed), 'Runtime evidence SHA-256')
                runtime.write_bytes(runtime_bytes)
            changed.write_bytes(checkpoint_bytes + b'\n')
            rejects('different-checkpoint-bytes-fail-signed-provenance-verification',
                    lambda: verify(archive, args.sha256, changed), 'provenance does not match')
        installed = stage/"Rook cài thử 'portable'"
        installed.mkdir()
        subprocess.run(['/usr/bin/ditto', '-x', '-k', archive, installed], check=True, timeout=30)
        bundle = installed/APP
        packaged = verify_bundle(bundle)
        check('macOS-extraction-preserves-signed-pair', packaged == {k: verified[k] for k in packaged})
        if 'dependency_inventory' in packaged['provenance']:
            resources = bundle/'Contents/Resources'
            provenance = packaged['provenance']
            notices = resources/'dependency-notices'
            lock_sha = fingerprint(resources/'Cargo.lock')['sha256']
            inventory = verify_inventory(notices, provenance['source_commit'], provenance['validated_pair'], lock_sha)
            check('packaged-inventory-and-notice-file-digests', bool(inventory['rust_runtime_packages']))
            altered = stage/'altered-notices'
            shutil.copytree(notices, altered)
            with next((altered/'texts').iterdir()).open('ab') as handle:
                handle.write(b'test corruption\n')
            rejects('modified-notice-fails-content-verification',
                    lambda: verify_inventory(altered, provenance['source_commit'], provenance['validated_pair'], lock_sha),
                    'Dependency notice content SHA-256 mismatch')
        broker = bundle/'Contents/MacOS/rook'
        worker = broker.with_name('rook-worker')

        # A worker-named file in the launch directory or PATH cannot become the sibling.
        cwd = stage/'Unrelated launch directory'
        cwd.mkdir()
        decoy = cwd/'rook-worker'
        decoy.write_text('#!/bin/sh\n: > wrong-worker-ran\nexit 7\n')
        decoy.chmod(0o755)
        env = {**os.environ, 'PATH': str(cwd) + ':/usr/bin:/bin:/usr/sbin:/sbin'}
        example = subprocess.run([broker, 'js', '--eval', '21 * 2', '--json'], cwd=cwd, env=env,
                                 capture_output=True, text=True, check=True, timeout=10)
        check('packaged-worker-used-away-from-checkout', json.loads(example.stdout)['result'] == '42'
              and not (cwd/'wrong-worker-ran').exists())
        out = args.output.parent.resolve()
        out.mkdir(parents=True, exist_ok=True)
        checks = [
            ('runtime', 'check_runtime.py', ['--require-heap-sandbox']),
            ('mcp', 'check_mcp.py', ['--output', str(out/'mcp.json')]),
            ('fetch', 'check_fetch.py', ['--output', str(out/'fetch.json')]),
        ]
        if args.history_scroll:
            checks.append(('history-scroll', 'check_history_scroll.py', ['--output', str(out/'history-scroll.json')]))
        for name, script, flags in checks:
            result = subprocess.run([sys.executable, ROOT/'scripts'/script, broker, *flags], cwd=cwd,
                                    capture_output=True, text=True, timeout=90)
            (out/f'{name}.log').write_text(result.stdout + result.stderr)
            check(f'packaged-{name}', result.returncode == 0)
        if args.form_selectors:
            from check_form_selectors import run_fixture
            form = {}
            run_fixture(broker, 'rook', form)
            (out/'form-selectors.json').write_text(json.dumps(form, indent=2)+'\n')
            check('packaged-form-state-and-native-actions', True)

        # Corruption is checked in a separate test copy and never launched.
        tampered = stage/'tampered.app'
        shutil.copytree(bundle, tampered)
        signed_worker = tampered/'Contents/MacOS/rook-worker'
        with signed_worker.open('r+b') as stream:
            stream.seek(4096)
            original = stream.read(1)
            stream.seek(4096)
            stream.write(bytes([original[0] ^ 1]))
        try:
            verify_bundle(tampered)
        except ValueError as error:
            check('modified-worker-fails-signature-verification', 'modified' in str(error) or 'invalid' in str(error))
        else:
            check('modified-worker-fails-signature-verification', False)

        metadata = bundle/'Contents/Resources/preview.json'
        with metadata.open('ab') as stream:
            stream.write(b'\n')
        try:
            verify_bundle(bundle)
        except ValueError as error:
            check('modified-provenance-fails-resource-seal', 'modified' in str(error) or 'invalid' in str(error))
        else:
            check('modified-provenance-fails-resource-seal', False)

        # Verify the regular-file-only ZIP contract without creating a link.
        invalid_zip = stage/'invalid.zip'
        member = zipfile.ZipInfo(f'{APP}/Contents/Resources/invalid')
        member.create_system = 3
        member.external_attr = (stat.S_IFLNK | 0o777) << 16
        member.compress_type = zipfile.ZIP_DEFLATED
        with zipfile.ZipFile(invalid_zip, 'x') as z:
            z.writestr(member, 'outside')
        invalid_output = stage/'invalid-extraction'
        invalid_output.mkdir()
        rejects('nonregular-archive-member', lambda: unpack(invalid_zip, invalid_output),
                'Invalid preview archive member')
        check('nonregular-member-not-extracted', not any(invalid_output.iterdir()))

    after = fingerprint(archive)
    check('retained-archive-unchanged', after == verified['archive'])
    args.output.write_text(json.dumps({'scope': 'Local arm64 preview relocated with macOS ditto. '
                                             'Archive digest, code seal, native runtime and MCP/Fetch tests.',
                                      'archive': after, 'results': results}, indent=2)+'\n')
    print(f'{len(results)} packaged preview checks passed')


if __name__ == '__main__':
    main()
