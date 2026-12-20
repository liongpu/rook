#!/usr/bin/env python3
"""Authenticate and install Rook for macOS using TUF over HTTPS."""

import argparse
from contextlib import contextmanager
from dataclasses import asdict
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import select
import shutil
import signal
import ssl
import stat
import subprocess
import time
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit
import zipfile

import certifi
from tuf.api import exceptions
from tuf.api.metadata import Metadata, Root
from tuf.ngclient import FetcherInterface, Updater, UpdaterConfig
import urllib3

from package_macos import (APP, CHUNK, COMMIT, DIGEST, GATES, MAX_ARCHIVE_BYTES, VERSION, require,
                           Distribution, distribution_args, distribution_from_args, required_runtime_gates,
                           unpack, verify_bundle)

TARGET = 'rook-macos-arm64-preview.zip'
PRODUCTION_TARGET = 'rook-macos-arm64.zip'
ROOT_LIMIT = 512_000
RUNTIME_REPORT_LIMIT = 16_384
MAX_SEQUENCE = 2**31 - 1
RELEASE = re.compile(r'([1-9][0-9]{0,9})-([0-9a-f]{64})')
STAGE_PREFIX = '.install-'


class PreviewFetcher(FetcherInterface):
    def __init__(self, repository, ca_file=None, *, distribution=None):
        base = urlsplit(repository)
        segments = base.path.strip('/').split('/') if base.path.strip('/') else []
        require(base.scheme == 'https' and base.hostname and base.username is None and base.password is None
                and base.port != 0 and not base.query and not base.fragment
                and all(re.fullmatch(r'[A-Za-z0-9_.-]+', p) and p not in ('.', '..') for p in segments),
                'Expected an HTTPS repository URL without credentials, query or fragment')
        self.origin = base.netloc
        self.prefix = '/' + ('/'.join(segments)+'/' if segments else '')
        self.base = f'https://{self.origin}{self.prefix}'
        target = PRODUCTION_TARGET if distribution else TARGET
        self.endpoint = re.compile(r'(metadata/[A-Za-z0-9.]+\.json|targets/(?:[0-9a-f]{64}\.)?'+re.escape(target)+r')')
        context = ssl.create_default_context(cafile=certifi.where())
        if ca_file is not None:
            context.load_verify_locations(cafile=str(ca_file))
        self.pool = urllib3.PoolManager(ssl_context=context, timeout=urllib3.Timeout(connect=5, read=5))

    def _fetch(self, url):
        location = urlsplit(url)
        require(location.scheme == 'https' and location.netloc == self.origin
                and not location.query and not location.fragment and location.path.startswith(self.prefix)
                and self.endpoint.fullmatch(location.path[len(self.prefix):]),
                'Update request is outside the configured repository')
        deadline = time.monotonic() + 60
        with self.pool.request('GET', url, headers={'Accept-Encoding': 'identity'},
                               redirect=False, retries=False, preload_content=False) as response:
            if response.status != 200:
                raise exceptions.DownloadHTTPError(f'Update repository HTTP {response.status}', response.status)
            if response.headers.get('Content-Encoding', 'identity').lower() != 'identity':
                raise exceptions.DownloadError('Unexpected update response content encoding')
            while chunk := response.read1(CHUNK, decode_content=False):
                if time.monotonic() >= deadline:
                    raise exceptions.DownloadError('Update response deadline exceeded')
                yield chunk


def initialize(state, root_file, digest, *, distribution=None):
    require(DIGEST.fullmatch(digest), 'Expected the independently provisioned root SHA-256')
    with root_file.open('rb') as stream:
        raw = stream.read(ROOT_LIMIT + 1)
    require(0 < len(raw) <= ROOT_LIMIT and hashlib.sha256(raw).hexdigest() == digest,
            'Trusted root SHA-256 mismatch or size limit exceeded')
    metadata = Metadata.from_bytes(raw)
    require(isinstance(metadata.signed, Root), 'Trust anchor must be TUF root metadata')
    metadata.signed.verify_delegate('root', metadata.signed_bytes, metadata.signatures)
    state.mkdir(mode=0o700)
    (state/'metadata').mkdir(mode=0o700)
    (state/'releases').mkdir(mode=0o700)
    if distribution:
        descriptor = os.open(state/'distribution.json', os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        with os.fdopen(descriptor, 'w') as policy:
            json.dump(asdict(distribution), policy)
    with (state/'metadata'/'root.json').open('xb') as root:
        root.write(raw)
    result = {'initialized': str(state), 'root_version': metadata.signed.version, 'root_sha256': digest}
    if distribution:
        result['distribution'] = asdict(distribution)
    return result


def installed_distribution(state):
    try:
        descriptor = os.open(state/'distribution.json', os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError:
        return None  # Preview states predate this file.
    with os.fdopen(descriptor, 'rb') as policy:
        mode = os.fstat(policy.fileno())
        require(stat.S_ISREG(mode.st_mode) and mode.st_uid == os.getuid() and not mode.st_mode & 0o077,
                'Update distribution policy must be a private regular file')
        raw = policy.read(1025)
    require(0 < len(raw) <= 1024, 'Invalid update distribution policy size')
    return Distribution(**json.loads(raw))


@contextmanager
def state_lock(state):
    mode = state.lstat()
    require(stat.S_ISDIR(mode.st_mode) and mode.st_uid == os.getuid() and not mode.st_mode & 0o077,
            'Update state must be an owner-only directory')
    require(all(p.is_dir() and not p.is_symlink() for p in (state/'metadata', state/'releases')),
            'Update state is incomplete')
    descriptor = os.open(state/'update.lock', os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    try:
        owned = os.fstat(descriptor)
        require(stat.S_ISREG(owned.st_mode) and owned.st_uid == os.getuid(), 'Invalid update lock')
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ValueError('An update is already using this installation') from error
        yield
    finally:
        os.close(descriptor)


def signed_release(target, distribution=None):
    custom = target.custom
    fields = {'sequence', 'version', 'source_commit'}
    if distribution:
        fields.add('distribution')
    require(isinstance(custom, dict) and set(custom) == fields,
            'Unexpected signed target metadata')
    if distribution:
        require(custom['distribution'] == asdict(distribution), 'Signed release differs from the pinned distribution')
    sequence = custom['sequence']
    require(type(sequence) is int and 0 < sequence <= MAX_SEQUENCE and VERSION.fullmatch(custom['version'])
            and COMMIT.fullmatch(custom['source_commit']) and 0 < target.length <= MAX_ARCHIVE_BYTES
            and set(target.hashes) == {'sha256'} and DIGEST.fullmatch(target.hashes['sha256']),
            'Invalid signed preview release metadata')
    return {**custom, 'archive': {'bytes': target.length, 'sha256': target.hashes['sha256']}}


def read_release(path):
    match = RELEASE.fullmatch(path.name)
    require(match and path.is_dir() and not path.is_symlink(), 'Invalid installed release directory')
    with (path/'release.json').open('rb') as stream:
        data = stream.read(16_385)
    require(len(data) <= 16_384, 'Installed release record exceeds its size limit')
    record = json.loads(data)
    require(record['release']['sequence'] == int(match[1]) and record['release']['archive']['sha256'] == match[2],
            'Installed release record differs from its directory')
    required_runtime_gates(record)
    return record


def active_release(state):
    pointer = state/'current'
    if not os.path.lexists(pointer):
        return None
    require(pointer.is_symlink(), 'Invalid current release pointer')
    relative = Path(os.readlink(pointer))
    require(len(relative.parts) == 2 and relative.parts[0] == 'releases' and RELEASE.fullmatch(relative.name),
            'Current pointer is outside the managed releases')
    path = state/relative
    return path, read_release(path)


def check_installed(path, release, record, distribution=None):
    require(record['release'] == release, 'Release sequence was reused for different content')
    signed = verify_bundle(path/APP, distribution)
    require(signed['executables'] == record['executables'], 'Installed executable pair differs from its record')
    require(required_runtime_gates(signed['provenance']) == required_runtime_gates(record),
            'Installed runtime gate profile differs from its record')


def verify_runtime(bundle, directory, *, timeout=30, required=GATES):
    directory.mkdir(mode=0o700)
    env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'HOME': str(directory), 'TMPDIR': str(directory)}
    output = bytearray()
    with subprocess.Popen([bundle/'Contents/MacOS/rook', 'sandbox-check'], cwd=directory, env=env,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          start_new_session=True) as probe:
        try:
            deadline = time.monotonic() + timeout
            while True:
                remaining = max(0, deadline-time.monotonic())
                require(remaining > 0 and select.select([probe.stdout], [], [], remaining)[0],
                        'Candidate sandbox-check timed out')
                chunk = os.read(probe.stdout.fileno(), min(CHUNK, RUNTIME_REPORT_LIMIT+1-len(output)))
                if not chunk:
                    break
                output.extend(chunk)
                require(len(output) <= RUNTIME_REPORT_LIMIT, 'Candidate sandbox-check report exceeds its size limit')
            require(probe.wait(timeout=max(0, deadline-time.monotonic())) == 0, 'Candidate sandbox-check failed')
        except subprocess.TimeoutExpired as error:
            raise ValueError('Candidate sandbox-check timed out') from error
        finally:
            try:
                os.killpg(probe.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            except PermissionError:
                # Darwin can report EPERM for a group whose leader just exited.
                # Preserve the actual check result only after confirming termination.
                if probe.poll() is None:
                    probe.kill()
                    raise
    try:
        gates = json.loads(output)
    except (UnicodeError, json.JSONDecodeError) as error:
        raise ValueError('Candidate sandbox-check returned invalid JSON') from error
    require(isinstance(gates, dict) and all(gates.get(name) is True for name in required)
            and all(value is True for value in gates.values()), 'Candidate sandbox-check did not pass the strict runtime gates')
    return len(gates)


def sync_path(path, *, directory=False):
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    if directory:
        flags |= os.O_DIRECTORY
    descriptor = os.open(path, flags)
    try:
        kind = stat.S_ISDIR if directory else stat.S_ISREG
        require(kind(os.fstat(descriptor).st_mode), 'Invalid release entry before sync')
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def sync_release(path):
    for entry in path.iterdir():
        if stat.S_ISDIR(entry.lstat().st_mode):
            sync_release(entry)
        else:
            sync_path(entry)
    sync_path(path, directory=True)


def clear_abandoned_stages(releases):
    # The installation lock excludes live staging directories from other updates.
    for path in releases.iterdir():
        if path.name.startswith(STAGE_PREFIX):
            info = path.lstat()
            if stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid() and not info.st_mode & 0o077:
                shutil.rmtree(path)


def activate(state, stage, path):
    pointer = stage/'current'
    pointer.symlink_to(path.relative_to(state))
    os.replace(pointer, state/'current')
    sync_path(state, directory=True)


def apply(state, repository, ca_file=None):
    state = state.absolute()
    with state_lock(state):
        clear_abandoned_stages(state/'releases')
        distribution = installed_distribution(state)
        fetcher = PreviewFetcher(repository, ca_file, distribution=distribution)
        try:
            return install(state, fetcher, distribution=distribution)
        finally:
            fetcher.pool.clear()


def install(state, fetcher, *, distribution=None):
    active = active_release(state)
    if active is not None:
        expected_policy = asdict(distribution) if distribution else None
        require(active[1]['release'].get('distribution') == expected_policy,
                'Installed release differs from the pinned distribution')
    config = UpdaterConfig(root_max_length=ROOT_LIMIT, snapshot_max_length=64 * 1024,
                           targets_max_length=64 * 1024, max_delegations=0)
    client = Updater(str(state/'metadata'), fetcher.base+'metadata/',
                     target_base_url=fetcher.base+'targets/', fetcher=fetcher, config=config, bootstrap=None)
    target_name = PRODUCTION_TARGET if distribution else TARGET
    target = client.get_targetinfo(target_name)
    require(target is not None, 'Repository has no signed target for the configured macOS channel')
    release = signed_release(target, distribution)
    minimum = GATES
    if active is not None:
        old_path, old_record = active
        minimum = required_runtime_gates(old_record)
        old_sequence = old_record['release']['sequence']
        require(old_sequence <= release['sequence'], 'Signed release would roll back the installed preview')
        if old_sequence == release['sequence']:
            check_installed(old_path, release, old_record, distribution)
            sync_path(state, directory=True)
            return {'outcome': 'already-current', 'release': release, 'bundle': str(old_path/APP)}

    releases = state/'releases'
    with TemporaryDirectory(prefix=STAGE_PREFIX, dir=releases) as work:
        stage = Path(work)
        archive = stage/target_name
        client.download_target(target, str(archive))
        candidate = stage/'candidate'
        candidate.mkdir()
        sealed = verify_bundle(unpack(archive, candidate), distribution)
        require(all(sealed['provenance'][key] == release[key] for key in ('version', 'source_commit')),
                'Verified bundle differs from signed release metadata')
        required = required_runtime_gates(sealed['provenance'])
        require(set(minimum).issubset(required), 'Signed release would weaken the installed runtime gates')
        runtime_checks = verify_runtime(candidate/APP, stage/'runtime-check', required=required)
        record = {'release': release, 'executables': sealed['executables']}
        if required != GATES:
            record['runtime_gates'] = list(required)
        (candidate/'release.json').write_text(json.dumps(record, indent=2)+'\n')
        final = releases/f"{release['sequence']}-{release['archive']['sha256']}"
        if os.path.lexists(final):
            # A prior attempt can stop after staging but before committing current.
            existing = read_release(final)
            check_installed(final, release, existing, distribution)
            require(existing == record, 'Staged preview differs from the verified target')
            sync_release(final)
        else:
            sync_release(candidate)
            candidate.rename(final)
        sync_path(releases, directory=True)
        activate(state, stage, final)
    return {'outcome': 'installed', 'release': release, 'bundle': str(final/APP), 'sandbox_checks': runtime_checks}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    init = commands.add_parser('init', help='Initialize private state with an independently pinned TUF root')
    init.add_argument('--state', type=Path, required=True)
    init.add_argument('--trusted-root', type=Path, required=True)
    init.add_argument('--root-sha256', required=True)
    distribution_args(init)
    update = commands.add_parser('apply', help='Verify the HTTPS repository and activate its signed package')
    update.add_argument('--state', type=Path, required=True)
    update.add_argument('--repository', required=True)
    update.add_argument('--ca-file', type=Path, help='Add a private HTTPS trust anchor for this repository')
    args = parser.parse_args()
    try:
        require(platform.system() == 'Darwin' and platform.machine() == 'arm64', 'Use an Apple Silicon Mac')
        result = (initialize(args.state, args.trusted_root, args.root_sha256,
                             distribution=distribution_from_args(args)) if args.command == 'init'
                  else apply(args.state, args.repository, args.ca_file))
        print(json.dumps(result, indent=2))
    except (ValueError, TypeError, KeyError, OSError, subprocess.TimeoutExpired, exceptions.RepositoryError, exceptions.DownloadError,
            urllib3.exceptions.HTTPError, zipfile.BadZipFile) as error:
        parser.exit(1, f'Rook macOS update: {error}\n')


if __name__ == '__main__':
    main()
