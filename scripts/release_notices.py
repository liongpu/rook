#!/usr/bin/env python3
"""Collect checksum-verified notices for the strict macOS runtime pair."""

import argparse
from hashlib import file_digest, sha256
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PROGRAMS = {'rook': 'rook-cli', 'rook-worker': 'rook-worker'}
TARGET = 'aarch64-apple-darwin'
GRAPH = ['tree', '--locked', '--offline', '--target', TARGET, '--features', 'rook-worker/v8-heap-sandbox',
         '-p', 'rook-cli', '-p', 'rook-worker', '--edges', 'normal,no-proc-macro', '--no-dedupe',
         '--prefix', 'depth', '--format', '{p}']
SOURCE_PATHS = ('Cargo.lock', 'Cargo.toml', 'crates', 'research/rook-js',
                'vendor/reqwest-0.13.5', 'vendor/url-2.5.9', 'build/v8-artifacts.json',
                'build/v8-heap-sandbox.json', 'licenses/rusty-v8-MIT.txt')
CRATE = re.compile(r'(\d+)([A-Za-z0-9_-]+) v([^\s]+)(?: .*)?')
NOTICE = re.compile(r'(?:LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)(?:[._-][A-Za-z0-9._-]+)?', re.I)
DIGEST = re.compile(r'[0-9a-f]{64}')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open('rb') as stream:
        return file_digest(stream, 'sha256').hexdigest()


def notices_from_archive(path, prefix, accepts):
    files = {}
    with tarfile.open(path, 'r:gz') as archive:
        for member in archive:
            if not member.isfile() or not member.name.startswith(prefix):
                continue
            relative = member.name[len(prefix):]
            name = PurePosixPath(relative)
            require(not name.is_absolute() and relative == name.as_posix() and '..' not in name.parts,
                    f'Unexpected archive member in {path.name}')
            if accepts(name):
                require(relative not in files, f'Duplicate archive member in {path.name}: {relative}')
                with archive.extractfile(member) as stream:
                    files[relative] = stream.read()
    return files


def verified_crate(cache, key, checksum):
    filename = '-'.join(key)+'.crate'
    for candidate in sorted(cache.glob(f'*/{filename}')):
        if digest(candidate) == checksum:
            return candidate
    raise ValueError(f'No checksum-verified Cargo cache archive for {filename}')


def cargo_graph(source):
    graph = subprocess.check_output(['sh', ROOT/'scripts/cargo.sh', *GRAPH], cwd=source, text=True, timeout=90)
    selected = {}
    root = None
    roots = set()
    for line in graph.splitlines():
        if not line.strip():
            continue
        parsed = CRATE.fullmatch(line)
        require(parsed is not None, f'Unexpected Cargo tree entry: {line}')
        depth, name, version = parsed.groups()
        if depth == '0':
            root = name
            roots.add(root)
        require(root in PROGRAMS.values(), 'Unexpected Cargo package root')
        selected.setdefault((name, version), set()).add(root)
    require(roots == set(PROGRAMS.values()), 'Cargo graph is missing a release program')
    return graph, selected


def cargo_products(log, pair):
    features = {}
    products = {}
    finished = []
    for line in log.read_text().splitlines():
        if not line.startswith('{'):
            continue
        event = json.loads(line)
        if event.get('reason') == 'build-finished':
            finished.append(event['success'])
        if event.get('reason') != 'compiler-artifact':
            continue
        target = event['target']
        if set(target['kind']).isdisjoint({'custom-build', 'proc-macro'}):
            features.setdefault(event['package_id'], set()).update(event['features'])
        if event.get('executable') and target['name'] in PROGRAMS and target['kind'] == ['bin']:
            name = target['name']
            path = Path(event['executable'])
            require(path.resolve() == Path(pair[name]['path']).resolve() and digest(path) == pair[name]['sha256'],
                    f'Cargo build output differs from the strict checkpoint: {name}')
            products[name] = dict(sha256=pair[name]['sha256'], features=sorted(event['features']))
    require(finished == [True] and set(products) == set(PROGRAMS)
            and 'v8-heap-sandbox' in products['rook-worker']['features'],
            'Cargo log must show both successful strict release artifacts')
    return features, products


def compile_inventory(source, validation, cargo_log, texts, rustc):
    commit = validation['source_commit']
    lock = source/'Cargo.lock'
    graph, selected = cargo_graph(source)
    features, products = cargo_products(cargo_log, validation['pair'])
    package_lock = {(row['name'], row['version']): row for row in tomllib.loads(lock.read_text())['package']}
    cache = Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))/'registry/cache'

    def store(original, data):
        require(bool(data), f'Empty notice: {original}')
        checksum = sha256(data).hexdigest()
        target = texts/checksum
        if not target.exists():
            target.write_bytes(data)
        return {'source_path': str(original), 'sha256': checksum, 'bytes': len(data)}

    packages = []
    for key, roots in sorted(selected.items()):
        name, version = key
        row = package_lock[key]
        source_id = row.get('source')
        if source_id:
            checksum = row['checksum']
            cooked = f'{source_id}#{name}@{version}'
            require(cooked in features, f'Cargo log lacks runtime artifact {name}@{version}')
            archive = verified_crate(cache, key, checksum)
            prefix = '-'.join(key)+'/'
            manifest = notices_from_archive(archive, prefix, lambda p: p.as_posix() == 'Cargo.toml')
            crate = tomllib.loads(manifest['Cargo.toml'].decode())['package']
            declared = crate.get('license-file')
            files = notices_from_archive(archive, prefix, lambda p: p.as_posix() == declared
                                         or (NOTICE.fullmatch(p.name) and (len(p.parts)==1 or name=='aws-lc-sys'))
                                         or (name=='v8' and p.as_posix()=='build/NOTICE'))
            if name == 'v8':
                files['retained/rusty-v8-MIT.txt'] = (source/'licenses/rusty-v8-MIT.txt').read_bytes()
            origin = dict(registry=source_id, archive_sha256=checksum, features=sorted(features[cooked]))
        elif (source/'vendor'/'-'.join(key)/'Cargo.toml').is_file():
            directory = source/'vendor'/'-'.join(key)
            crate = tomllib.loads((directory/'Cargo.toml').read_text())['package']
            files = {str(path.relative_to(directory)):path.read_bytes() for path in directory.iterdir()
                     if path.is_file() and (NOTICE.fullmatch(path.name) or path.name==crate.get('license-file'))}
            origin = dict(repository_path=directory.relative_to(source).as_posix(), source_commit=commit)
        else:
            require((source/'crates'/name/'Cargo.toml').is_file(), f'Unclassified local runtime dependency: {name}')
            continue
        require(files and (crate.get('license') or crate.get('license-file')), f'Missing declared attribution for {name}@{version}')
        packages.append(dict(name=name,version=version,programs=sorted(roots),declared_license=crate.get('license'),
                             declared_license_file=crate.get('license-file'),**origin,
                             notices=[store(path,data) for path,data in sorted(files.items())]))

    v8_pins = json.loads((source/'build/v8-heap-sandbox.json').read_bytes())
    v8_commit = json.loads((source/'build/v8-artifacts.json').read_bytes())['v8_commit']
    v8_source = ROOT/'target/v8-heap-source/upstream-v8.tar.gz'
    upstream_digest = digest(v8_source)
    require(upstream_digest == v8_pins['v8_source']['sha256'], 'The upstream V8 source archive differs from its pin')
    files = notices_from_archive(v8_source, f'v8-{v8_commit}/', lambda p: NOTICE.fullmatch(p.name) or p.as_posix()=='DEPS')
    deps = files.pop('DEPS')
    native = [{'component':'V8 upstream source', 'revision':v8_commit, 'archive_sha256':upstream_digest,
               'notices':[store(path,data) for path,data in sorted(files.items())]}]
    native_config = json.loads((ROOT/'build/native-v8-notices.json').read_bytes())
    require(native_config['v8_commit'] == v8_commit, 'Native notices refer to another V8 revision')
    for row in native_config['files']:
        path = ROOT/row['path']
        revision = row['url'].split('/+/')[1].split('/')[0]
        require(revision.encode() in deps and digest(path) == row['sha256'] and path.stat().st_size == row['bytes'],
                f'Native notice revision or digest differs: {path.name}')
        native.append(dict(component=row['component'], revision=revision, source_url=row['url'],
                           notices=[store(path.relative_to(ROOT), path.read_bytes())]))

    toolchain = subprocess.check_output([rustc,'-vV'],text=True,timeout=10).strip()
    sysroot = Path(subprocess.check_output([rustc,'--print','sysroot'],text=True,timeout=10).strip())
    docs = sysroot/'share/doc/rust'
    runtime_notices = [docs/'COPYRIGHT-library.html', *sorted((docs/'licenses').glob('*.txt'))]
    native.append(dict(component='Rust standard library distribution', rustc=toolchain,
                       notices=[store(path.relative_to(docs),path.read_bytes()) for path in runtime_notices]))
    return dict(format=1, target=TARGET, source_commit=commit, cargo_lock_sha256=digest(lock),
                cargo_graph_sha256=sha256(graph.replace(str(source.resolve()), '<source>').encode()).hexdigest(),
                cargo_build_log_sha256=digest(cargo_log), executables=products,
                rust_runtime_packages=packages,native_source_notices=native)


def verify_inventory(directory, commit, pair, lock_sha256):
    require(directory.is_dir() and not directory.is_symlink()
            and {p.name for p in directory.iterdir()} == {'inventory.json','texts'}, 'Invalid dependency notice directory')
    index, texts = directory/'inventory.json', directory/'texts'
    require(index.is_file() and not index.is_symlink() and texts.is_dir() and not texts.is_symlink(),
            'Invalid dependency inventory or notice files')
    inventory = json.loads(index.read_bytes())
    require(inventory['format']==1 and inventory['target']==TARGET and inventory['source_commit']==commit
            and inventory['cargo_lock_sha256']==lock_sha256
            and {name:item['sha256'] for name,item in inventory['executables'].items()}
            == {name:row['sha256'] for name,row in pair.items()}, 'Dependency inventory provenance differs from the strict pair')
    seen = {}
    for field in ('rust_runtime_packages','native_source_notices'):
        require(inventory[field], f'Empty inventory group: {field}')
        for component in inventory[field]:
            require(component['notices'], 'Component has no accompanying notices')
            for notice in component['notices']:
                sha = notice['sha256']
                require(DIGEST.fullmatch(sha) and (sha not in seen or seen[sha] == notice['bytes']),
                        'Invalid notice digest or size in the inventory')
                seen[sha] = notice['bytes']
    require({p.name for p in texts.iterdir()} == set(seen), 'Dependency notice file list differs from inventory')
    for sha,size in seen.items():
        path = texts/sha
        require(path.is_file() and not path.is_symlink() and path.stat().st_size==size and digest(path)==sha,
                'Dependency notice content SHA-256 mismatch')
    return inventory


def main():
    from package_macos import read_checkpoint

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--checkpoint',type=Path,required=True)
    parser.add_argument('--cargo-build-log',type=Path,required=True)
    parser.add_argument('--rustc',type=Path,required=True,help='Rust compiler used for the recorded build')
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    output = args.output.absolute()
    output.parent.mkdir(parents=True,exist_ok=True)
    require(not os.path.lexists(output), 'Dependency notice output already exists')
    validation = read_checkpoint(args.checkpoint)
    commit = validation['source_commit']
    with TemporaryDirectory(prefix='.rook-notices-',dir=output.parent) as work:
        stage = Path(work)
        source = stage/'source'
        source.mkdir()
        raw = subprocess.check_output(['git','-C',ROOT,'archive',commit,*SOURCE_PATHS],timeout=90)
        with tarfile.open(fileobj=io.BytesIO(raw)) as archive:
            archive.extractall(source,filter='data')
        result = stage/'result'
        texts = result/'texts'
        texts.mkdir(parents=True)
        inventory = compile_inventory(source,validation,args.cargo_build_log,texts,args.rustc)
        (result/'inventory.json').write_text(json.dumps(inventory,indent=2)+'\n')
        verify_inventory(result,commit,validation['pair'],digest(source/'Cargo.lock'))
        result.rename(output)
    print(json.dumps(dict(source_commit=commit,packages=len(inventory['rust_runtime_packages']),
                          native_source_groups=len(inventory['native_source_notices']),
                          unique_notice_files=len(list((output/'texts').iterdir())),
                          inventory_sha256=digest(output/'inventory.json')),indent=2))


if __name__ == '__main__':
    main()
