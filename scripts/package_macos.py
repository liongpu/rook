#!/usr/bin/env python3
"""Package and inspect Rook for macOS."""

import argparse
from dataclasses import asdict, dataclass
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import platform
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import tomllib
import zipfile

from release_notices import verify_inventory

ROOT = Path(__file__).resolve().parents[1]
APP = 'Rook.app'
IDENTIFIER = 'local.rook.preview'
PROGRAMS = ('rook', 'rook-worker')
JIT = {'com.apple.security.cs.allow-jit': True}
GATES = (
    'v8_heap_sandbox_enforced', 'read_denied', 'write_denied',
    'network_denied', 'process_denied', 'parent_deadline_enforced', 'ipc_bound_enforced',
)
WORKER_HEAP_GATE = 'worker_rust_heap_enforced'
KNOWN_GATES = (*GATES, WORKER_HEAP_GATE)
MAX_ARCHIVE_BYTES = 128 * 1024 * 1024
MAX_INSTALLED_BYTES = 256 * 1024 * 1024
MAX_FILES = 512
CHUNK = 1024 * 1024
COMMIT = re.compile(r'[0-9a-f]{40}')
DIGEST = re.compile(r'[0-9a-f]{64}')
VERSION = re.compile(r'[0-9]+\.[0-9]+\.[0-9]+')
TEAM = re.compile(r'[A-Z0-9]{10}')
BUNDLE_ID = re.compile(r'[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+')
CERTIFICATE_ID = re.compile(r'[0-9A-Fa-f]{40}')
NOTARY_ID = re.compile(r'[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}')


def require(condition, message):
    if not condition:
        raise ValueError(message)


@dataclass(frozen=True)
class Distribution:
    team_id: str
    bundle_id: str

    def __post_init__(self):
        require(isinstance(self.team_id, str) and TEAM.fullmatch(self.team_id), 'Invalid Apple Team ID')
        require(isinstance(self.bundle_id, str) and len(self.bundle_id) <= 155
                and BUNDLE_ID.fullmatch(self.bundle_id) and self.bundle_id.lower() != IDENTIFIER,
                'Expected a production bundle identifier')

    def requirement(self, identifier):
        return (f'=anchor apple generic and identifier "{identifier}"'
                ' and certificate 1[field.1.2.840.113635.100.6.2.6] exists'
                ' and certificate leaf[field.1.2.840.113635.100.6.1.13] exists'
                f' and certificate leaf[subject.OU] = "{self.team_id}"')


def distribution_args(parser):
    parser.add_argument('--team-id', help='Apple Developer team trusted for production distribution')
    parser.add_argument('--bundle-id', help='Production macOS application identifier')


def distribution_from_args(args):
    if args.team_id is None and args.bundle_id is None:
        return None
    return Distribution(args.team_id, args.bundle_id)


def run(*command, cwd=None, env=None, timeout=120):
    result = subprocess.run(command, cwd=cwd, env=env, capture_output=True, timeout=timeout)
    if result.returncode:
        raise ValueError(result.stderr.decode(errors='replace').strip() or f'{command[0]} failed')
    return result


def fingerprint(path):
    with path.open('rb') as stream:
        return {'bytes': os.fstat(stream.fileno()).st_size,
                'sha256': hashlib.file_digest(stream, 'sha256').hexdigest()}


def copy_bounded(source, target, limit):
    copied = 0
    while chunk := source.read(CHUNK):
        copied += len(chunk)
        require(copied <= limit, 'Package size limit exceeded')
        target.write(chunk)
    return copied


def info(version, identifier=IDENTIFIER):
    return {
        'CFBundleIdentifier': identifier,
        'CFBundleName': 'Rook',
        'CFBundleExecutable': 'rook',
        'CFBundlePackageType': 'APPL',
        'CFBundleShortVersionString': version,
        'CFBundleVersion': '1',
        'LSMinimumSystemVersion': '13.0',
    }


def check_linkage(binary):
    arch = run('/usr/bin/lipo', '-archs', binary).stdout.decode().strip()
    require(arch == 'arm64', f'Expected arm64 Mach-O at {binary.name}')
    load = run('/usr/bin/vtool', '-show-build', binary).stdout.decode()
    require(re.search(r'(?m)^\s*platform MACOS\s*$', load)
            and re.search(r'(?m)^\s*minos 13\.0\s*$', load),
            f'Expected a macOS 13.0 deployment target at {binary.name}')
    libraries = run('/usr/bin/otool', '-L', binary).stdout.decode().splitlines()[1:]
    require(libraries and all(line.lstrip().startswith(('/usr/lib/', '/System/Library/')) for line in libraries),
            f'Unexpected non-system linkage at {binary.name}')
    return [line.strip().split(' (compatibility version', 1)[0] for line in libraries]


def check_signature(path, identifier, entitlements, distribution=None):
    detail = run('/usr/bin/codesign', '-dvv', path).stderr.decode().splitlines()
    require(f'Identifier={identifier}' in detail
            and any(line.startswith('CodeDirectory ') and re.search(r'flags=0x[0-9a-f]+\([^)]*\bruntime\b', line)
                    for line in detail), f'Unexpected signing identity or runtime flags at {path.name}')
    if distribution is None:
        require('Signature=adhoc' in detail, f'Expected an ad-hoc preview signature at {path.name}')
    else:
        require('Signature=adhoc' not in detail and f'TeamIdentifier={distribution.team_id}' in detail
                and any(line.startswith('Timestamp=') for line in detail),
                f'Expected a timestamped Developer ID signature for the configured team at {path.name}')
        run('/usr/bin/codesign', '--verify', '--strict', '-R', distribution.requirement(identifier), path)
    xml = run('/usr/bin/codesign', '-d', '--entitlements', '-', '--xml', path).stdout
    require((plistlib.loads(xml) if xml else {}) == entitlements, f'Unexpected entitlements at {path.name}')


def required_runtime_gates(record):
    gates = record.get('runtime_gates', list(GATES))
    require(isinstance(gates, list) and gates == [gate for gate in KNOWN_GATES if gate in gates]
            and all(gate in gates for gate in GATES), 'Invalid preview runtime gate profile')
    return tuple(gates)


def verify_bundle(bundle, distribution=None):
    contents = bundle/'Contents'
    programs = contents/'MacOS'
    require({p.name for p in programs.iterdir()} == set(PROGRAMS), 'Unexpected executable pair')
    run('/usr/bin/codesign', '--verify', '--deep', '--strict', bundle)
    identifier = distribution.bundle_id if distribution else IDENTIFIER
    check_signature(bundle, identifier, {}, distribution)
    check_signature(programs/'rook-worker', identifier+'.worker', JIT, distribution)
    record = 'release.json' if distribution else 'preview.json'
    channel = 'production' if distribution else 'local-preview'
    provenance = json.loads((contents/'Resources'/record).read_text())
    require(provenance['format'] == 1 and provenance['channel'] == channel
            and VERSION.fullmatch(provenance['version']) and COMMIT.fullmatch(provenance['source_commit']),
            'Invalid package provenance')
    gates = required_runtime_gates(provenance)
    if distribution:
        require(provenance.get('distribution') == asdict(distribution) and gates == KNOWN_GATES
                and 'dependency_inventory' in provenance, 'Production package lacks the required release evidence')
        run('/usr/bin/xcrun', 'stapler', 'validate', bundle)
    require(plistlib.loads((contents/'Info.plist').read_bytes()) == info(provenance['version'], identifier),
            'Package Info.plist differs from provenance')
    require(fingerprint(programs/'rook-worker') == provenance['signed_worker'],
            'Signed worker differs from the preview provenance')
    resources = contents/'Resources'
    notices = resources/'dependency-notices'
    if 'dependency_inventory' in provenance or os.path.lexists(notices):
        verify_inventory(notices, provenance['source_commit'], provenance['validated_pair'],
                         fingerprint(resources/'Cargo.lock')['sha256'])
        require(provenance.get('dependency_inventory') == fingerprint(notices/'inventory.json'),
                'Dependency inventory differs from the preview provenance')
    return {'provenance': provenance, 'executables': {n: fingerprint(programs/n) for n in PROGRAMS},
            'linked_libraries': {n: check_linkage(programs/n) for n in PROGRAMS}}


def unpack(archive, empty_dir):
    # The preview format contains regular files only. Its exact paths are
    # reconstructed inside a new private directory without following links.
    with zipfile.ZipFile(archive) as z:
        members = z.infolist()
        require(0 < len(members) <= MAX_FILES, 'Invalid preview file count')
        require(sum(m.file_size for m in members) <= MAX_INSTALLED_BYTES, 'Preview expands beyond its size limit')
        names = set()
        for m in members:
            name = PurePosixPath(m.filename)
            mode = m.external_attr >> 16
            require(m.orig_filename == m.filename and m.filename.startswith(APP+'/Contents/')
                    and m.filename == name.as_posix()
                    and all(part not in ('.', '..') and re.fullmatch(r'[A-Za-z0-9_.-]+', part) for part in name.parts)
                    and stat.S_ISREG(mode) and not m.is_dir()
                    and m.compress_type == zipfile.ZIP_DEFLATED and not m.flag_bits & 1,
                    'Invalid preview archive member')
            key = m.filename.lower()
            require(key not in names, 'Duplicate preview archive member')
            names.add(key)
            path = empty_dir.joinpath(*name.parts)
            path.parent.mkdir(parents=True, exist_ok=True)
            with z.open(m) as source, path.open('xb') as target:
                require(copy_bounded(source, target, m.file_size) == m.file_size, 'Incomplete preview archive member')
            path.chmod(0o755 if name.parts[:3] == (APP, 'Contents', 'MacOS') else 0o644)
    return empty_dir/APP


def copy_release_materials(commit, resources):
    # Read materials from the exact source checkpoint, even if HEAD moved.
    archive = run('git', '-C', ROOT, 'archive', '--format=tar', commit, 'Cargo.lock',
                  'THIRD_PARTY_NOTICES.md', 'licenses',
                  'vendor/reqwest-0.13.5/LICENSE-APACHE', 'vendor/reqwest-0.13.5/LICENSE-MIT',
                  'vendor/url-2.5.9/LICENSE-APACHE', 'vendor/url-2.5.9/LICENSE-MIT').stdout
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        for entry in tar:
            if entry.isdir():
                continue
            name = PurePosixPath(entry.name)
            require(entry.isfile() and not name.is_absolute() and '..' not in name.parts,
                    'Invalid release material in the source checkpoint')
            target = resources.joinpath(*name.parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            with tar.extractfile(entry) as source, target.open('xb') as output:
                shutil.copyfileobj(source, output)


def write_archive(bundle, archive):
    with zipfile.ZipFile(archive, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for path in sorted(bundle.rglob('*')):
            if path.is_file():
                z.write(path, path.relative_to(bundle.parent).as_posix())
    require(archive.stat().st_size <= MAX_ARCHIVE_BYTES, 'Preview archive exceeds its size limit')


def read_checkpoint(checkpoint):
    data = checkpoint.read_bytes()
    report = json.loads(data)
    require(isinstance(report, dict), 'Expected a strict checkpoint object')
    if 'release_pair' in report:
        commit = report['git_commit']
        pair = report['release_pair']
        runtime_file = checkpoint.with_name('runtime.json')
        runtime = runtime_file.read_bytes()
        require(hashlib.sha256(runtime).hexdigest() == report['reports_sha256']['runtime.json'],
                'Runtime evidence SHA-256 differs from the strict checkpoint')
        gates = json.loads(runtime)
    else:
        commit = report.get('runtime_source_commit') or report['source_commit']
        pair = report['executables']['strict']
        gates = report['validation']['post_cleanup_sandbox']
    require(isinstance(commit, str) and COMMIT.fullmatch(commit), 'Invalid checkpoint source commit')
    require(isinstance(gates, dict) and all(gates.get(name) is True for name in GATES),
            'Checkpoint does not prove the strict worker runtime gates')
    require(all(DIGEST.fullmatch(pair[name]['sha256']) for name in PROGRAMS),
            'Checkpoint is missing strict executable SHA-256 values')
    manifest = run('git', '-C', ROOT, 'show', f'{commit}:Cargo.toml').stdout.decode()
    version = tomllib.loads(manifest)['workspace']['package']['version']
    require(VERSION.fullmatch(version) and report.get('version', version) == version,
            'Checkpoint version differs from the runtime source commit')
    return {'source_commit': commit, 'version': version, 'pair': pair,
            'runtime_gates': [name for name in KNOWN_GATES if gates.get(name) is True],
            'validation_sha256': hashlib.sha256(data).hexdigest()}


def check_checkpoint_pair(actual, expected, name):
    require(actual['sha256'] == expected['sha256']
            and ('bytes' not in expected or actual['bytes'] == expected['bytes']),
            f'{name} differs from the strict checkpoint pair')


def signing_arguments(distribution, identity, notary_profile, dependency_notices):
    if distribution is None:
        require(identity is None and notary_profile is None, 'Provide the production Team ID and bundle identifier')
        return ['--sign', '-']
    require(isinstance(identity, str) and CERTIFICATE_ID.fullmatch(identity),
            'Expected the fingerprint of a Developer ID Application identity')
    require(isinstance(notary_profile, str) and notary_profile.strip() and not notary_profile.startswith('-'),
            'Expected a Keychain profile for notarization')
    require(dependency_notices is not None, 'Production packages require verified dependency notices')
    available = run('/usr/bin/security', 'find-identity', '-v', '-p', 'codesigning').stdout.decode().splitlines()
    require(any(re.fullmatch(r'\s*[0-9]+\) '+identity.upper()
                             +r' "Developer ID Application: .+ \('+distribution.team_id+r'\)"\s*', line)
                for line in available),
            'No matching Developer ID Application identity for the configured team')
    return ['--sign', identity.upper(), '--timestamp']


def notarize(bundle, archive, profile):
    write_archive(bundle, archive)
    reply = run('/usr/bin/xcrun', 'notarytool', 'submit', archive, '--keychain-profile', profile,
                '--wait', '--timeout', '20m', '--output-format', 'json', timeout=1800)
    receipt = json.loads(reply.stdout)
    require(isinstance(receipt, dict), 'Invalid Apple notarization receipt')
    request_id = receipt.get('id')
    require(receipt.get('status') == 'Accepted' and isinstance(request_id, str) and NOTARY_ID.fullmatch(request_id),
            f'Apple did not accept notarization request {request_id!r}')
    archive.unlink()
    run('/usr/bin/xcrun', 'stapler', 'staple', bundle)
    return {'id': request_id, 'status': 'Accepted'}


def build(rook, checkpoint, output, dependency_notices=None, *, distribution=None, identity=None,
          notary_profile=None):
    packager = Path(__file__).resolve()
    recipe = fingerprint(packager)
    signing = signing_arguments(distribution, identity, notary_profile, dependency_notices)
    rook = rook.resolve(strict=True)
    require(rook.name == 'rook', 'Expected the validated rook executable')
    validation = read_checkpoint(checkpoint)
    if distribution:
        require(validation['runtime_gates'] == list(KNOWN_GATES), 'Production requires all strict runtime gates')
    commit = validation['source_commit']
    version = validation['version']
    identifier = distribution.bundle_id if distribution else IDENTIFIER
    output = output.absolute()
    output.parent.mkdir(parents=True, exist_ok=True)
    require(not os.path.lexists(output), 'Preview output already exists')
    with TemporaryDirectory(prefix='.rook-preview-', dir=output.parent) as work:
        temp = Path(work)
        bundle = temp/APP
        contents = bundle/'Contents'
        programs, resources = contents/'MacOS', contents/'Resources'
        programs.mkdir(parents=True)
        resources.mkdir()
        validated = {}
        for name in PROGRAMS:
            source = rook.with_name(name)
            shutil.copyfile(source, programs/name)
            (programs/name).chmod(0o755)
            actual = fingerprint(programs/name)
            check_checkpoint_pair(actual, validation['pair'][name], name)
            check_linkage(programs/name)
            validated[name] = actual
        (contents/'Info.plist').write_bytes(plistlib.dumps(info(version, identifier)))
        copy_release_materials(commit, resources)
        entitlement_file = temp/'jit.plist'
        entitlement_file.write_bytes(plistlib.dumps(JIT))
        run('/usr/bin/codesign', '--force', *signing, '--options', 'runtime',
            '--identifier', identifier+'.worker', '--entitlements', entitlement_file, programs/'rook-worker')
        provenance = {'format': 1, 'channel': 'production' if distribution else 'local-preview',
                      'version': version, 'source_commit': commit,
                      'validated_pair': validated, 'validation_sha256': validation['validation_sha256'],
                      'packager_sha256': recipe['sha256'], 'signed_worker': fingerprint(programs/'rook-worker'),
                      'runtime_gates': validation['runtime_gates']}
        if distribution:
            provenance['distribution'] = asdict(distribution)
        if dependency_notices is not None:
            notices = resources/'dependency-notices'
            lock_sha = fingerprint(resources/'Cargo.lock')['sha256']
            verify_inventory(dependency_notices, commit, validated, lock_sha)
            shutil.copytree(dependency_notices, notices, symlinks=True)
            verify_inventory(notices, commit, validated, lock_sha)
            provenance['dependency_inventory'] = fingerprint(notices/'inventory.json')
        record = 'release.json' if distribution else 'preview.json'
        (resources/record).write_text(json.dumps(provenance, indent=2)+'\n')
        run('/usr/bin/codesign', '--force', *signing, '--options', 'runtime', bundle)
        receipt = None
        if distribution:
            run('/usr/bin/codesign', '--verify', '--deep', '--strict', bundle)
            check_signature(bundle, identifier, {}, distribution)
            check_signature(programs/'rook-worker', identifier+'.worker', JIT, distribution)
            receipt = notarize(bundle, temp/'submission.zip', notary_profile)
        archive = temp/'distribution.zip'
        write_archive(bundle, archive)
        with TemporaryDirectory(prefix='rook-relocated-preview-') as relocated:
            installed = unpack(archive, Path(relocated))
            result = verify_bundle(installed, distribution)
            smoke = Path(relocated)/'Unrelated working directory'
            smoke.mkdir()
            probe = run(installed/'Contents/MacOS/rook', 'sandbox-check', cwd=smoke,
                        env={'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'HOME': str(smoke), 'TMPDIR': str(smoke)})
            gates = json.loads(probe.stdout)
        require(all(gates.get(name) is True for name in required_runtime_gates(provenance))
                and all(value is True for value in gates.values()), 'Packaged worker failed the runtime gates')
        require(fingerprint(packager) == recipe, 'Package builder changed during verification')
        result.update(archive=fingerprint(archive), sandbox=gates)
        if receipt:
            result['notarization'] = receipt
        # Same-volume hard link publishes a complete archive without replacing an existing file.
        os.link(archive, output)
    return result


def verify(archive, expected, checkpoint=None, *, distribution=None):
    require(DIGEST.fullmatch(expected), 'Expected a lowercase SHA-256 digest')
    validation = read_checkpoint(checkpoint) if checkpoint is not None else None
    with TemporaryDirectory(prefix='rook-preview-verify-') as work:
        stage = Path(work)
        snapshot = stage/'archive.zip'
        with archive.open('rb') as source, snapshot.open('xb') as target:
            copy_bounded(source, target, MAX_ARCHIVE_BYTES)
        digest = fingerprint(snapshot)
        require(digest['sha256'] == expected, 'Preview archive SHA-256 mismatch')
        extract = stage/'extracted'
        extract.mkdir()
        result = verify_bundle(unpack(snapshot, extract), distribution)
        if validation is not None:
            provenance = result['provenance']
            require(all(provenance[key] == validation[key]
                        for key in ('source_commit', 'version', 'validation_sha256')),
                    'Signed bundle provenance does not match the strict checkpoint')
            require(required_runtime_gates(provenance) == tuple(validation['runtime_gates']),
                    'Signed runtime gate profile differs from the strict checkpoint')
            for name in PROGRAMS:
                check_checkpoint_pair(provenance['validated_pair'][name], validation['pair'][name], name)
        result['archive'] = digest
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    pack = commands.add_parser('build', help='Create a preview or notarized production package from a strict checkpoint pair')
    pack.add_argument('--rook', type=Path, required=True)
    pack.add_argument('--checkpoint', type=Path, required=True)
    pack.add_argument('--output', type=Path, required=True)
    pack.add_argument('--dependency-notices', type=Path, help='Seal the matching verified dependency inventory and notices')
    distribution_args(pack)
    pack.add_argument('--signing-identity', help='Developer ID Application certificate fingerprint')
    pack.add_argument('--notary-profile', help='Keychain profile configured for notarytool')
    inspect = commands.add_parser('verify', help='Inspect a release ZIP using a separately retained digest')
    inspect.add_argument('archive', type=Path)
    inspect.add_argument('--sha256', required=True)
    inspect.add_argument('--checkpoint', type=Path, help='Also verify the signed source and executable provenance')
    distribution_args(inspect)
    args = parser.parse_args()
    try:
        require(platform.system() == 'Darwin' and platform.machine() == 'arm64', 'Use an Apple Silicon Mac')
        distribution = distribution_from_args(args)
        if args.command == 'build':
            result = build(args.rook, args.checkpoint, args.output, args.dependency_notices,
                           distribution=distribution, identity=args.signing_identity, notary_profile=args.notary_profile)
        else:
            result = verify(args.archive, args.sha256, args.checkpoint, distribution=distribution)
        print(json.dumps(result, indent=2))
    except (OSError, ValueError, KeyError, TypeError, zipfile.BadZipFile, tarfile.TarError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f'Rook macOS package: {error}\n')


if __name__ == '__main__':
    main()
