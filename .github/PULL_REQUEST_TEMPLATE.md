## Summary

- What changed and why?

## Type of Change

- [ ] Bug fix (`fix`)
- [ ] New feature (`feat`)
- [ ] Performance improvement (`perf`)
- [ ] Documentation (`docs`)
- [ ] Security / Sandbox hardening (`security`)

## Verification

- [ ] `sh scripts/cargo.sh fmt --all --check`
- [ ] `CARGO_TARGET_DIR=target/rook-stall-strict sh scripts/build.sh --heap-sandbox`
- [ ] `target/rook-stall-strict/release/rook sandbox-check` (25/25 passing)
- [ ] Relevant test suite (`cargo test` / `scripts/check_next_level.py`)
- [ ] Confirmed no secrets, tokens, private keys, or personal paths are included
