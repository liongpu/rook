# Startup experiment, rejected as the default

`native-policy-prototype.patch` is an archived, unlinked experiment against the
0.56 profiling source. It moves the same deny-default Seatbelt policy from
`sandbox-exec` into a new worker-only Rust FFI crate. It adds an invalid-policy
failure probe, quoted-path test and native denial gates. Do not apply it as a
release security fix. The current browser retains the pre-exec sandbox launcher.

The pre-formal 510-workflow ordinary-build A/B gave zero-header-delay p50
19.973 -> 18.687 ms, with sampled whole-tree RSS 18,137,088 -> 21,168,128 bytes.
At25/100ms controlled header delays, the new p50 was slightly higher. All samples,
including outliers, are retained in validation's pre-measure startup diagnostics.
The prototype binary preceded one private path-validator source edit, so this
was never a frozen source-matched release pair. These observations do not prove
an isolated speed benefit or security equivalence. No prototype binary is shipped.

Trusted dyld/static/Rust setup would run before sandbox activation, unlike the
existing pre-exec launcher. This wider bootstrap boundary and higher measured RSS
did not justify the modest observed zero-delay benefit. The archived policy still
uses private macOS APIs; hard CPU/RSS quotas, signed App Sandbox, V8 heap sandbox,
sustained fuzz and an independent audit remain open.

Interface contract was checked against Chromium's `sandbox/mac/seatbelt.cc`
(decoded source SHA-256 and original URL are in the patch), plus local SDK symbol
exports. It uses flags0 and a NULL-terminated empty parameter list, frees only the
system-returned error buffer, and requires `sandbox_check(pid,NULL,0)==1`.
No Chromium implementation is copied into the browser. Source review and these
native probes do not establish support across other SDK/OS versions.

The shipped change is the separate compile-time `startup-profile` diagnostic
feature. The normal pair compiles its markers out; instrumentation is never a
performance-win input. See [startup profiling](../../docs/STARTUP-PROFILE.md).

## Later cold-start experiments

[ipc-before-v8.patch](ipc-before-v8.patch) is a separate unlinked experiment.
It starts the bounded IPC threads after the private acknowledgement and before
V8 preparation. The tracing, native bootstrap and document checks passed. In
two alternating 510-workflow runs, p50 was higher at every header-delay setting.
Host load varied and included a separate build. The normal worker keeps the
existing order. The raw phase and A/B results are in `reports/cold-launch`.

Fat LTO also passed the native and navigation gates. It reduced the broker from
6,369,312 to 5,963,328 bytes. Two alternating runs showed no repeatable p50 gain
without a header delay. Rook keeps ThinLTO. Both runs used the same strict V8
archive and pre-exec launcher. The build override follows the [Cargo profile documentation](https://doc.rust-lang.org/cargo/reference/profiles.html#lto).
