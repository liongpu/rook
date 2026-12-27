# Fuzzing the native DOM and worker ingress

`html_dom` exercises Rook's production HTML tokenizer and tree builder in both
scripting modes. It checks parent and child links, acyclicity, arena bounds,
template ownership, snapshot references, and context-dependent fragment
replacement. It checks that the arena is valid after fragment rejection as well.
An independent preorder walk checks the descendant iterator in every connected
and detached tree. It also checks which duplicate ID is returned first in that
tree, including inside template contents and shadow roots.

`worker_ingress` runs arbitrary framed input through the private NDJSON reader
and source assembler. Structured inputs exercise the production encoder and
assembler for document loads and resource delivery. The harness checks exact
round trips across UTF-8 chunk boundaries and requires rejection when a transfer
omits a chunk.

## Build and run on macOS arm64

Use Apple Command Line Tools, Python 3.11+, and rustup. Run from the repository
root. Run separately from release builds, tests and packaging. Reuse
`target/rook-stall-strict` with only the retained release pair present.
The subshell keeps the nightly toolchain selection local. `fuzz/Cargo.lock`
pins fuzz dependencies separately from the shipping workspace.

```sh
(
  set -eu
  export RUSTUP_HOME="$PWD/target/defensive-fuzz-rustup"
  rustup toolchain install nightly-2026-12-15 --profile minimal
  rook_fuzz_cargo="$(rustup which --toolchain nightly-2026-12-15 cargo)"
  export PATH="${rook_fuzz_cargo%/*}:$PATH"
  export CARGO_TARGET_DIR="$PWD/target/rook-stall-strict"
  if ! test -x target/defensive-fuzz-tools/bin/cargo-fuzz; then
    cargo install cargo-fuzz --version 0.13.2 --locked \
      --root "$PWD/target/defensive-fuzz-tools"
  fi
  export PATH="$PWD/target/defensive-fuzz-tools/bin:$PATH"
  cargo fetch --locked --manifest-path fuzz/Cargo.toml --target aarch64-apple-darwin
  CARGO_NET_OFFLINE=true cargo fuzz build --fuzz-dir fuzz \
    --target-dir "$CARGO_TARGET_DIR" --target aarch64-apple-darwin \
    --sanitizer address
)

python3 -B scripts/fuzz_native.py \
  --binaries target/rook-stall-strict/aarch64-apple-darwin/release \
  --work target/defensive-fuzz-run \
  --reports reports/defensive-fuzz/run --seconds 300
```

Choose fresh work and report paths for each run. Pass `--target html_dom` or
`--target worker_ingress` to run a single target with its usual seed offset.
The report records exactly which targets ran. By default the runner starts both
instrumented targets from owned fixtures, enables leak detection, and retains
the logs and corpus locally. Each mutation is limited to 16 KiB and eight
seconds. The parent samples RSS twice per second and terminates its own fuzz
process group above a 2 GiB sample. This external sampler keeps the detached
libFuzzer RSS thread out of the leak check. Sampling can miss short peaks.

`fuzz.json` records the tool flags, run duration, execution and coverage
counters, sampled peak RSS, process exit, and SHA-256 of seeds, local source
inputs and executables. Coverage counters describe the instrumented target
and dependencies together. After recording results, preserve findings, remove
the generated fuzz executables and build caches, and verify the retained pair
again. These harnesses exercise only the Rust libraries
and their dependencies. Release testing of V8 bindings, networking, rendering,
worker isolation, upstream conformance, and sustained fuzz coverage stays open.
[cargo-fuzz setup](https://rust-fuzz.github.io/book/cargo-fuzz/setup.html) ·
[Rust AddressSanitizer](https://doc.rust-lang.org/unstable-book/compiler-flags/sanitizer.html)
