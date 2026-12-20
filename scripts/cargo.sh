#!/bin/sh
# Use the existing toolchain without changing the user's global shell config.
set -eu
if command -v cargo >/dev/null 2>&1; then
    exec cargo "$@"
fi
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) toolchain="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin" ;;
    *) echo "Cargo is not on PATH. Install Rust or select an existing toolchain." >&2; exit 1 ;;
esac
if [ ! -x "$toolchain/cargo" ]; then
    echo "Cargo is not on PATH and the local stable toolchain was not found." >&2
    exit 1
fi
PATH="$toolchain:$PATH"
export PATH
# This pre-existing macOS toolchain's rust-objcopy needs its sibling LLVM
# library on the loader path. Keep the fix local to this wrapper invocation.
DYLD_LIBRARY_PATH="$toolchain/../lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
export DYLD_LIBRARY_PATH
exec "$toolchain/cargo" "$@"
