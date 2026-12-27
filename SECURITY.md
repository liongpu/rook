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

## Defense-in-Depth Security Architecture

Rook's threat model assumes every fetched webpage, script, stylesheet, and HTTP response is hostile. Untrusted parsing, layout, and V8 JavaScript execution live strictly inside the isolated `rook-worker` process, while credentials, networking, cookies, and encrypted profiles stay in the trusted `rook` broker.

### 1. OS Kernel Process Sandboxing (`rook-worker`)

| Platform | Kernel Isolation Controls | Active Verification |
| :--- | :--- | :---: |
| **macOS (`arm64`)** | Apple Seatbelt (`sandbox-exec` default deny), `POSIX_SPAWN_CLOEXEC_DEFAULT`, `chdir("/")`, `RLIMIT_CPU`, V8 Heap Sandbox (32 MiB JS heap + 224 MiB Rust allocator cap) | `rook sandbox-check` (25/25) |
| **Linux (`x86_64`)** | Landlock LSM read-only allowlist, `PR_SET_NO_NEW_PRIVS`, `seccomp-bpf` filter blocking networking, `execve`/`fork`, `x32` ABI (`nr >= 0x4000_0000` -> `KILL_PROCESS`), `io_uring`, `bpf`, `userfaultfd`, `perf_event_open`, `memfd_create`, `unshare`/`setns`, `process_vm_*`, `keyctl`, `ptrace`; `/proc/self/fd` close-all; `chdir("/")`; `/proc` CPU/RSS watchdog | `rook sandbox-check` (24/24) + `rook resource-check` |
| **Windows (`x86_64`)** | Zero-capability Windows AppContainer, Job Object (`ActiveProcessLimit = 1`, `KILL_ON_JOB_CLOSE`, `UILIMIT_ALL`), `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, `PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY` (DEP, SEHOP, Heap Terminate, Bottom-Up + High-Entropy ASLR, Strict Handle Checks, Extension Point Disable, Image Load No Remote / No Low Label), `BCryptGenRandom` session IDs | `rook.exe sandbox-check` (24/24) |

### 2. Network, SSRF & Proxy Hardening (`rook-net`)

- Pinned `rustls` TLS (`aws-lc-rs`) with bundled Mozilla WebPKI roots (no relaxed cert verification).
- Strict SSRF protection across direct connections, redirects, and explicit `--proxy` routes: blocks loopback, RFC 1918 private networks, CGNAT (`100.64.0.0/10`), link-local and cloud metadata (`169.254.169.254`, `metadata.google.internal`), IPv4-mapped IPv6 (`::ffff:127.0.0.1`), IPv6 ULA/link-local, and `*.localhost`/`*.local`/`*.internal` unless explicitly opted in via `--allow-loopback-origin`.
- Strict RFC 9110 HTTP token and CRLF/NUL validation in proxy HTTP/1.1 transport to prevent header injection and request smuggling.

### 3. Local IPC, Daemon & Profile Protection (`rook-cli`)

- Persistent profiles encrypted at rest with `AES-256-GCM` (`aws-lc-rs`, random 96-bit nonces per save), owner-only `0600` files inside `0700` directories, symlink refusal, and `O_EXCL` atomic temp-file writes with random suffixes.
- Warm CLI daemon binds inside an owner-only `0700` directory (`$XDG_RUNTIME_DIR/rook/daemon.sock` or `$TMPDIR/rook-daemon-<user>/daemon.sock`) before `chmod 0600` and refuses symlinks.
- Reproducible/privacy-clean builds remap local host and Cargo paths via `--remap-path-prefix`.

### 4. Prompt-Injection Defense (`rook-layout`, `rook-dom`)

- Real computed CSS and layout geometry strip hidden text (`display: none`, `visibility: hidden`, `opacity <= 0.05`, `font-size <= 1px`, transparent/same-color text, zero-size `overflow: hidden`, `clip-path`/`clip`/`transform: scale(0)`, off-screen positioning, `hidden`/`inert`/`aria-hidden`) from Markdown and ARIA outputs.
- Invisible Unicode Tag ASCII-smuggling (`U+E0000..U+E007F`), Bidi override/isolate controls (`U+202A..U+202E`, `U+2066..U+2069`), and zero-width stealth characters are stripped before returning text to LLMs.
