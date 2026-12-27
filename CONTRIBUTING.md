# Contributing to Rook

Thank you for your interest in contributing to Rook. Every change—whether from maintainers or external contributors—follows a pull-request workflow so `main` stays clean, tested, and auditable.

## Branch & Pull Request Workflow

1. **Fork the repository** (for external contributors) or **create a new branch** from `main`:
   - `feat/<short-name>` for new features
   - `fix/<short-name>` for bug fixes
   - `docs/<short-name>` for documentation updates
   - `perf/<short-name>` for performance improvements
2. **Never push directly to `main`.** Direct pushes, force-pushes, and branch deletions on `main` are blocked by repository branch protection.
3. **Keep commits focused and descriptive** using Semantic Versioning (`MAJOR.MINOR.PATCH`) and conventional prefixes (`feat:`, `fix:`, `perf:`, `docs:`, `chore:`).
4. **Never commit sensitive data**: API keys, tokens, `.env` files, private SSH keys, certificates, or `.rkp` browser profiles must never be tracked.
5. **Open a Pull Request** targeting `main` using the PR template, wait for CI checks and maintainer review, and merge via **Squash and merge**.

## Local Verification Before Opening a PR

Run these checks locally before submitting your PR:

```bash
# Formatting & lint
sh scripts/cargo.sh fmt --all --check

# Build strict release pair + run all 14 offline source/supply-chain verifiers
CARGO_TARGET_DIR=target/rook-stall-strict sh scripts/build.sh --heap-sandbox

# Active OS sandbox + V8 heap sandbox probes (25/25 must pass)
target/rook-stall-strict/release/rook sandbox-check

# Integration suite
python3 scripts/check_next_level.py target/rook-stall-strict/release/rook
python3 scripts/check_fetch.py target/rook-stall-strict/release/rook
```

## Security & Supply-Chain Boundaries

- Do not weaken OS sandbox rules (`sandbox-exec`, Linux Landlock / `seccomp-bpf`), V8 Heap Sandbox enforcement, SSRF private-IP blocking, or pinned `rustls` TLS verification.
- Do not modify SHA-256 pinned upstream sources without updating and documenting the corresponding offline verifier in `scripts/verify_*.py`.
- Do not add CAPTCHA/WAF evasion or stealth bypass logic; Rook reports access blocks honestly via `rook_diagnose`.
