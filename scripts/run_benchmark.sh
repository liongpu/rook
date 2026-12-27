#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
sh scripts/build.sh
rook_baseline="$(python3 scripts/prepare_obscura.py)"
if [ ! -x target/benchmark-env/bin/python ]; then python3 -m venv target/benchmark-env; fi
target/benchmark-env/bin/pip install --disable-pip-version-check -r benchmarks/requirements.txt
target/benchmark-env/bin/python scripts/check_cpu_accounting.py
exec target/benchmark-env/bin/python scripts/benchmark_browsers.py --obscura "$rook_baseline" "$@"
