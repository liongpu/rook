# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in Rook, including sandbox escapes, SSRF bypasses, TLS validation flaws, IPC framing issues, or encrypted profile leaks, **please do not open a public GitHub issue**.

Instead, use GitHub's **Private Vulnerability Reporting** ("Security" tab -> "Report a vulnerability") on this repository. Include:

- A clear description of the issue and affected component (`rook-cli`, `rook-worker`, `rook-net`, `rook-runtime`, etc.)
- Minimal reproduction steps or proof of concept
- Expected vs. observed security boundary behavior

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `1.x.x` | Yes |
| `< 1.0.0` | No |

## Security Model Summary

- `rook-worker` runs inside an OS sandbox with zero network, filesystem, or child-process privileges.
- Each navigation creates a fresh V8 isolate inside the V8 Heap Sandbox (32 MiB JS heap cap, 224 MiB Rust worker allocator cap).
- All TLS, SSRF checks, proxy transport, cookies, and AES-256-GCM profiles (`0600`) live strictly in the trusted `rook` broker process.
- Verify active sandbox enforcement locally at any time with `rook sandbox-check`.
