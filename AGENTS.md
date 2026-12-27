# Rook workspace

Keep a single local Rook browser build for testing. Reuse
`target/rook-stall-strict` as the Cargo target directory and run the
`rook` and `rook-worker` pair from its `release` directory. Build in place.
Avoid parallel builds, extra Cargo target directories for Rook, and retained
copies of the browser pair in ZIP archives, app bundles, or staging folders.

Run packaging and installed-app checks serially with the build and test
workflow. Preserve the evidence, then remove generated installer archives,
unpacked app bundles and intermediate executables. When validating different
revisions, run one revision at a time and retain the measurements and hashes.

After a test run, keep the current executable pair and necessary test inputs.
Remove superseded Rook builds and generated caches. Preserve repository source,
the research interpreter, existing working changes, test fixtures, validation
reports, and the pinned external benchmark engines and build dependencies.
