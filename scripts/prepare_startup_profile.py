#!/usr/bin/env python3
"""Build a separate compile-time diagnostic pair and bind it to exact inputs."""
import sys
sys.dont_write_bytecode = True
import argparse
import datetime
import hashlib
import json
import os
import subprocess
from pathlib import Path
from checkpoint import frozen

R = Path(__file__).resolve().parents[1]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--heap-sandbox', action='store_true')
    parser.add_argument('--target-dir', type=Path, default=R/'target/startup-profile')
    parser.add_argument('--output', type=Path, default=R/'target/startup-profile-build.json')
    args = parser.parse_args()
    target = (R/args.target_dir).resolve()
    before = frozen()
    command = ['sh', 'scripts/build.sh']
    if args.heap_sandbox:
        command.append('--heap-sandbox')
    command.extend(['--features', 'rook-cli/startup-profile,rook-worker/startup-profile'])
    subprocess.run(command, cwd=R, env={**os.environ, 'CARGO_TARGET_DIR': str(target)}, check=True, timeout=600)
    if frozen() != before:
        raise RuntimeError('Source/harness changed during diagnostic build')
    release = target/'release'
    pair = {str(release/n): hashlib.sha256((release/n).read_bytes()).hexdigest() for n in ['rook', 'rook-worker']}
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), command=command, heap_sandbox=args.heap_sandbox, source_files_sha256=before, diagnostic_pair_sha256=pair, inputs_unchanged=True)
    output = R/args.output
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, indent=2)+'\n')
    print('Separate startup-profile feature pair built with unchanged inputs')

if __name__ == '__main__':
    main()
