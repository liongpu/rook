#!/usr/bin/env python3
"""Prepare the arm64 macOS V8 archive and Rust bindings for the strict heap sandbox."""
import base64
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
CONFIG = ROOT / 'build/v8-heap-sandbox.json'
PUBLISHED = ROOT / 'build/v8-artifacts.json'
PROBE_LOCK = ROOT / 'build/v8-heap-probe.Cargo.lock'
SOURCE = ROOT / 'target/v8-heap-source'
BUILD = ROOT / 'target/v8-heap-build'
ARTIFACT = ROOT / 'target/v8-heap-artifact'
PAGE_BUDGET_PATCH = ROOT / 'build/v8-patches/page-backing-store-budget.patch'
PATCHED_FILES = ('include/v8-array-buffer.h', 'src/objects/backing-store.h',
                 'src/objects/backing-store.cc')
FILES = ('librusty_v8.a', 'src_binding.rs', 'v8-array-buffer.h')
FLAGS = 'v8_enable_turbofan=true symbol_level=0 v8_enable_memory_corruption_api=false'
PROBE = '''#[path = "../../../crates/rook-runtime/src/heap_sandbox.rs"]
mod heap_sandbox;
fn main() {
    heap_sandbox::configure();
    v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
    v8::V8::initialize();
    heap_sandbox::verify();
    drop(v8::Isolate::new(Default::default()));
    println!("Linked V8 initialized with its strict heap sandbox");
}
'''


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def archive_files_digest(path):
    # Gitiles regenerates the compressed tar envelope. Pin the regular files,
    # including their paths and Git executable bits, independently of it.
    files = {}
    with tarfile.open(path, 'r:gz') as source:
        for member in source:
            if member.isdir():
                continue
            name = Path(member.name)
            mode = member.mode & 0o777
            if (not member.isfile() or name.is_absolute() or '..' in name.parts
                    or name in files or mode not in (0o644, 0o755)):
                raise ValueError(f'Unexpected file in Gitiles archive: {member.name}')
            with source.extractfile(member) as contents:
                files[name] = (mode, hashlib.file_digest(contents, 'sha256').hexdigest())
    result = hashlib.sha256()
    for name, (mode, digest_hex) in sorted(files.items(), key=lambda item: item[0].as_posix()):
        result.update(f'100{mode:o} {name.as_posix()}\0{digest_hex}\n'.encode())
    return result.hexdigest()


def fetch(destination, url, sha256, *, decode=False, compute_digest=digest):
    def matches(path):
        try:
            return path.is_file() and compute_digest(path) == sha256
        except (tarfile.TarError, EOFError, ValueError):
            return False

    if matches(destination):
        return
    pending = destination.with_suffix('.download')
    subprocess.run(['curl', '--fail', '--silent', '--show-error', '--location',
                    '--retry', '2', '--max-time', '180', '--output', str(pending), url], check=True)
    if decode:
        pending.write_bytes(base64.b64decode(pending.read_bytes(), validate=True))
    if not matches(pending):
        pending.unlink()
        raise SystemExit(f'Unexpected SHA-256 for {destination.name}')
    pending.replace(destination)


def unpack(archive, destination, *, prefix='', missing_only=False, only=None):
    destination = destination.resolve()
    with tarfile.open(archive) as source:
        for member in source:
            if not member.isfile() or not member.name.startswith(prefix):
                continue
            relative = Path(member.name.removeprefix(prefix))
            if relative.is_absolute() or '..' in relative.parts:
                raise ValueError(f'Unsafe tar path {member.name}')
            if only is not None and relative.as_posix() not in only:
                continue
            target = destination / relative
            if not target.resolve().is_relative_to(destination):
                raise ValueError(f'Tar target leaves source directory: {target}')
            if missing_only and target.exists():
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            pending = target.with_name(f'{target.name}.extracting')
            with source.extractfile(member) as reader, pending.open('wb') as writer:
                shutil.copyfileobj(reader, writer)
            pending.chmod(member.mode & 0o755)
            pending.replace(target)


def write_if_changed(path, text):
    if not path.is_file() or path.read_text() != text:
        path.write_text(text)


def main():
    if (platform.system(), platform.machine()) != ('Darwin', 'arm64'):
        raise SystemExit('The Rook heap sandbox source build is configured for macOS arm64')
    published = json.loads(PUBLISHED.read_text())
    config = json.loads(CONFIG.read_text())
    lock = tomllib.loads((ROOT / 'Cargo.lock').read_text())
    v8 = next(package for package in lock['package'] if package['name'] == 'v8')
    version, commit = v8['version'], published['v8_commit']
    if version != published['crate_version']:
        raise SystemExit('The V8 source and workspace versions differ')
    provenance = dict(config_sha256=digest(CONFIG), published_manifest_sha256=digest(PUBLISHED),
                      crate_sha256=v8['checksum'], crate_version=version, v8_commit=commit,
                      target=config['target'], flags=FLAGS, preparation_sha256=digest(Path(__file__)),
                      native_startup_sha256=digest(ROOT / 'crates/rook-runtime/src/heap_sandbox.rs'),
                      page_budget_patch_sha256=digest(PAGE_BUDGET_PATCH))
    record = ARTIFACT / 'manifest.json'
    if record.is_file():
        cached = json.loads(record.read_text())
        # The script digest records how the artifact was produced. Cache reuse
        # depends on the inputs and build flags, including the strict probe.
        probe_sha256 = hashlib.sha256(PROBE.encode()).hexdigest()
        if (all(cached['source'].get(key) == value for key, value in provenance.items()
                if key != 'preparation_sha256')
                and cached.get('probe_sha256') == probe_sha256
                and cached.get('probe_lock_sha256') == digest(PROBE_LOCK)
                and all((ARTIFACT / name).is_file()
                        and digest(ARTIFACT / name) == cached['sha256'].get(name) for name in FILES)):
            print(ARTIFACT)
            return

    crate = SOURCE / f'v8-{version}'
    package = SOURCE / f'v8-{version}.crate'
    fetch(package, f'https://static.crates.io/crates/v8/{package.name}', v8['checksum'])
    unpack(package, SOURCE, missing_only=True)

    # The Cargo package omits assets used only by the source build.
    full_v8 = SOURCE / 'upstream-v8.tar.gz'
    fetch(full_v8, f'https://codeload.github.com/denoland/v8/tar.gz/{commit}',
          config['v8_source']['sha256'])
    unpack(full_v8, crate / 'v8', prefix=f'v8-{commit}/', missing_only=True)
    # Patch checksum-verified files separately, then retain the timestamps of
    # identical files so an engine rebuild can reuse unaffected native objects.
    with tempfile.TemporaryDirectory(prefix='patch-v8-', dir=SOURCE) as directory:
        staged = Path(directory)
        unpack(package, staged, prefix=f'v8-{version}/v8/', only=PATCHED_FILES)
        subprocess.run(['patch', '-p1', '-f', '--fuzz=0', '-i', str(PAGE_BUDGET_PATCH)],
                       cwd=staged, stdout=sys.stderr, check=True)
        for name in PATCHED_FILES:
            target = crate / 'v8' / name
            if digest(staged / name) != digest(target):
                (staged / name).replace(target)
    icu = crate / 'third_party/icu/common/icudtl.dat'
    icu.parent.mkdir(parents=True, exist_ok=True)
    fetch(icu, config['icu']['url'], config['icu']['decoded_sha256'], decode=True)
    chromium = SOURCE / 'chromium-rust.tar.gz'
    fetch(chromium, config['chromium_rust']['url'], config['chromium_rust']['files_sha256'],
          compute_digest=archive_files_digest)
    unpack(chromium, crate / 'third_party/rust/chromium_crates_io', missing_only=True)

    (SOURCE / 'src').mkdir(exist_ok=True)
    write_if_changed(SOURCE / 'Cargo.toml', f'''[package]
name = "rook-heap-sandbox-probe"
version = "0.1.0"
edition = "2024"

[workspace]

[dependencies]
v8 = {{ path = "v8-{version}", features = ["v8_enable_sandbox", "v8_enable_pointer_compression"] }}
''')
    write_if_changed(SOURCE / 'src/main.rs', PROBE)
    write_if_changed(SOURCE / 'Cargo.lock', PROBE_LOCK.read_text())
    # Metagen's nested GN invocation falls back to the unversioned Python name.
    tools = SOURCE / 'bin'
    tools.mkdir(exist_ok=True)
    python_alias = tools / 'python'
    if not python_alias.exists():
        python_alias.symlink_to(Path(sys.executable).resolve())
    environment = os.environ.copy()
    environment.setdefault('SSL_CERT_FILE', '/etc/ssl/cert.pem')
    environment.setdefault('DEVELOPER_DIR', '/Applications/Xcode.app/Contents/Developer')
    environment.update(V8_FROM_SOURCE='1', CARGO_TARGET_DIR=str(BUILD), EXTRA_GN_ARGS=FLAGS,
                       LIBCLANG_PATH=str(crate / 'third_party/llvm-libclang/lib'),
                       PATH=str(tools) + os.pathsep + environment.get('PATH', ''))
    environment.pop('CLANG_BASE_PATH', None)
    environment.pop('GN_ARGS', None)
    subprocess.run(['sh', 'scripts/cargo.sh', 'build', '--release', '--locked', '--jobs', '8',
                    '--manifest-path', str(SOURCE / 'Cargo.toml')], cwd=ROOT, env=environment,
                   stdout=sys.stderr, check=True)
    subprocess.run([BUILD / 'release/rook-heap-sandbox-probe'], stdout=sys.stderr, check=True)

    gn = BUILD / 'release/gn_out'
    arguments = (gn / 'args.gn').read_text()
    if digest(PAGE_BUDGET_PATCH) != provenance['page_budget_patch_sha256']:
        raise SystemExit('The page budget patch changed during the V8 build')
    for flag in ('v8_enable_sandbox = true', 'v8_enable_pointer_compression = true',
                 'v8_enable_memory_corruption_api = false'):
        if flag not in arguments.splitlines():
            raise SystemExit(f'Unexpected V8 build configuration: {flag}')
    ARTIFACT.mkdir(exist_ok=True)
    for name, path in zip(FILES, (gn / 'obj/librusty_v8.a', gn / 'src_binding.rs',
                                  crate / 'v8/include/v8-array-buffer.h'), strict=True):
        temporary = ARTIFACT / f'{name}.tmp'
        shutil.copyfile(path, temporary)
        temporary.replace(ARTIFACT / name)
    pending = record.with_suffix('.tmp')
    pending.write_text(json.dumps(dict(source=provenance, gn_args=arguments,
                                      probe_sha256=hashlib.sha256(PROBE.encode()).hexdigest(),
                                      probe_lock_sha256=digest(SOURCE / 'Cargo.lock'),
                                      sha256={name: digest(ARTIFACT / name) for name in FILES}), indent=2) + '\n')
    pending.replace(record)
    print(ARTIFACT)


if __name__ == '__main__':
    SOURCE.mkdir(parents=True, exist_ok=True)
    with (SOURCE / '.prepare.lock').open('a') as lock_file:
        fcntl.flock(lock_file, fcntl.LOCK_EX)
        main()
