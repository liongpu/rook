#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
python3 scripts/verify_html_tree_tests.py --check
python3 scripts/verify_psl.py --check
python3 scripts/verify_reqwest.py --check
python3 scripts/verify_url.py --check
python3 scripts/verify_process_usage.py --check
python3 scripts/verify_wake_channel.py --check
python3 scripts/verify_fonts.py --check
python3 scripts/verify_layout.py --check
python3 scripts/verify_images.py --check
python3 scripts/verify_encoding.py --check
python3 scripts/verify_script_fixtures.py --check
python3 scripts/verify_raster.py --check
python3 scripts/generate_entities.py --check
python3 scripts/generate_unicode_editing.py --check
# Strip local host and workspace paths from compiled binaries for reproducibility and privacy.
rook_cargo_home="${CARGO_HOME:-$HOME/.cargo}"
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/rook --remap-path-prefix=$rook_cargo_home=/cargo --remap-path-prefix=$HOME=/build"
export RUSTFLAGS
if [ "${1-}" = "--heap-sandbox" ]; then
    shift
    rook_v8_sandbox="$(python3 scripts/prepare_v8_heap_sandbox.py)"
    rook_v8_sandbox_sha="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["sha256"]["librusty_v8.a"])' "$rook_v8_sandbox/manifest.json")"
    MACOSX_DEPLOYMENT_TARGET=13.0 V8_FROM_SOURCE=0 RUSTY_V8_ARCHIVE="$rook_v8_sandbox/librusty_v8.a" \
        RUSTY_V8_ARCHIVE_SHA256="$rook_v8_sandbox_sha" \
        RUSTY_V8_SRC_BINDING_PATH="$rook_v8_sandbox/src_binding.rs" \
        sh scripts/cargo.sh build --release --locked --features rook-worker/v8-heap-sandbox "$@"
    exit
fi
rook_v8_archive="$(python3 scripts/prepare_v8.py)"
RUSTY_V8_ARCHIVE="$rook_v8_archive" sh scripts/cargo.sh build --release --locked "$@"
