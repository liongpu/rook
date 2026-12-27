#!/usr/bin/env python3
"""Create a TUF trust root or sign an immutable Rook macOS repository."""

import argparse
from dataclasses import asdict
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
from tempfile import TemporaryDirectory
import zipfile

from cryptography.hazmat.primitives.serialization import load_pem_private_key
from securesystemslib.signer import CryptoSigner
from tuf.api import exceptions
from tuf.api.metadata import MetaFile, Metadata, Root, Snapshot, TargetFile, Targets, Timestamp

from package_macos import (DIGEST, MAX_ARCHIVE_BYTES, copy_bounded, distribution_args, distribution_from_args,
                           require, unpack, verify_bundle)
from update_macos_preview import MAX_SEQUENCE, PRODUCTION_TARGET, ROOT_LIMIT, TARGET

ROLES = ('root', 'targets', 'snapshot', 'timestamp')


def new_root(keys):
    keys.mkdir(mode=0o700)
    root = Metadata(Root(expires=datetime.now(timezone.utc)+timedelta(days=365), consistent_snapshot=True))
    root_signer = CryptoSigner.generate_ed25519()
    for role in ROLES:
        signer = root_signer if role == 'root' else CryptoSigner.generate_ed25519()
        root.signed.add_key(signer.public_key, role)
        descriptor = os.open(keys/f'{role}.pem', os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, 'wb') as stream:
            stream.write(signer.private_bytes)
    root.sign(root_signer)
    data = root.to_bytes()
    (keys/'root.json').write_bytes(data)
    return {'trusted_root': str(keys/'root.json'), 'root_sha256': hashlib.sha256(data).hexdigest()}


def signed_bytes(root, keys, role, payload):
    metadata = Metadata(payload)
    keyids = root.signed.roles[role].keyids
    require(len(keyids) == 1 and root.signed.roles[role].threshold == 1,
            'This preview publisher requires one key per online TUF role')
    private = (keys/f'{role}.pem').absolute()
    descriptor = os.open(private, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(descriptor, 'rb') as stream:
        mode = os.fstat(stream.fileno())
        require(stat.S_ISREG(mode.st_mode) and mode.st_uid == os.getuid() and not mode.st_mode & 0o077,
                f'Signing key for {role} must be a private regular file')
        pem = stream.read(16_385)
    require(len(pem) <= 16_384, 'Signing key exceeds the size limit')
    signer = CryptoSigner(load_pem_private_key(pem, None), root.signed.keys[keyids[0]])
    metadata.sign(signer)
    root.signed.verify_delegate(role, metadata.signed_bytes, metadata.signatures)
    return metadata.to_bytes()


def publish(archive, sha256, sequence, keys, root_file, output, *, now=None, distribution=None):
    require(0 < sequence <= MAX_SEQUENCE and DIGEST.fullmatch(sha256), 'Invalid release sequence or archive digest')
    with root_file.open('rb') as stream:
        root_bytes = stream.read(ROOT_LIMIT + 1)
    require(len(root_bytes) <= ROOT_LIMIT, 'TUF root exceeds its size limit')
    root = Metadata.from_bytes(root_bytes)
    require(isinstance(root.signed, Root) and root.signed.consistent_snapshot,
            'Expected a TUF root with consistent snapshots enabled')
    root.signed.verify_delegate('root', root.signed_bytes, root.signatures)
    # Expirations are UTC and limited independently by each TUF role.
    now = now or datetime.now(timezone.utc)
    output.parent.mkdir(parents=True, exist_ok=True)
    require(not os.path.lexists(output), 'Repository output already exists')
    with TemporaryDirectory(prefix='.rook-repository-', dir=output.parent) as work:
        stage = Path(work)
        target_name = PRODUCTION_TARGET if distribution else TARGET
        local = stage/target_name
        with archive.open('rb') as source, local.open('xb') as target:
            copy_bounded(source, target, MAX_ARCHIVE_BYTES)
        target = TargetFile.from_file(target_name, str(local), ['sha256'])
        require(target.hashes['sha256'] == sha256, 'Preview archive SHA-256 mismatch')
        extract = stage/'verify'
        extract.mkdir()
        bundle = verify_bundle(unpack(local, extract), distribution)
        proven = bundle['provenance']
        custom = {'sequence': sequence, 'version': proven['version'], 'source_commit': proven['source_commit']}
        if distribution:
            custom['distribution'] = asdict(distribution)
        target.unrecognized_fields['custom'] = custom
        targets = signed_bytes(root, keys, 'targets', Targets(
            version=sequence, expires=now+timedelta(days=30), targets={target_name: target},
        ))
        snapshot = signed_bytes(root, keys, 'snapshot', Snapshot(
            version=sequence, expires=now+timedelta(days=7),
            meta={'targets.json': MetaFile.from_data(sequence, targets, ['sha256'])},
        ))
        timestamp = signed_bytes(root, keys, 'timestamp', Timestamp(
            version=sequence, expires=now+timedelta(days=1),
            snapshot_meta=MetaFile.from_data(sequence, snapshot, ['sha256']),
        ))
        output.mkdir()
        (output/'targets').mkdir()
        metadata = output/'metadata'
        metadata.mkdir()
        local.rename(output/'targets'/target.get_prefixed_paths()[0])
        (metadata/f'{root.signed.version}.root.json').write_bytes(root_bytes)
        (metadata/f'{sequence}.targets.json').write_bytes(targets)
        (metadata/f'{sequence}.snapshot.json').write_bytes(snapshot)
        # Expose timestamp only after the referenced targets and metadata exist.
        last = stage/'timestamp.json'
        last.write_bytes(timestamp)
        last.rename(metadata/'timestamp.json')
    result = {'repository': str(output), 'sequence': sequence, 'archive_sha256': sha256}
    if distribution:
        result['distribution'] = asdict(distribution)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    init = commands.add_parser('new-root', help='Create four independent Ed25519 keys and the public root')
    init.add_argument('--keys', type=Path, required=True)
    release = commands.add_parser('publish', help='Sign a verified package into a new repository directory')
    release.add_argument('--archive', type=Path, required=True)
    release.add_argument('--sha256', required=True)
    release.add_argument('--sequence', type=int, required=True)
    release.add_argument('--keys', type=Path, required=True)
    release.add_argument('--root', type=Path, required=True)
    release.add_argument('--output', type=Path, required=True)
    distribution_args(release)
    args = parser.parse_args()
    try:
        result = (new_root(args.keys) if args.command == 'new-root' else
                  publish(args.archive, args.sha256, args.sequence, args.keys, args.root, args.output,
                          distribution=distribution_from_args(args)))
        print(json.dumps(result, indent=2))
    except (OSError, ValueError, TypeError, KeyError, subprocess.TimeoutExpired, exceptions.RepositoryError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f'Rook macOS publisher: {error}\n')


if __name__ == '__main__':
    main()
