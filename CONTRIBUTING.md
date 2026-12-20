# Contributing to Rook

Use one commit for one coherent change. Write a subject that identifies the affected behavior. In the body, explain why the change is needed and record the checks you ran. Keep generated builds, profiles, benchmark output, account data and credentials out of commits.

For engine changes, add or update a fixture when it catches a regression across the broker and worker boundary. Keep the test inputs and expected outputs reproducible. In benchmark reports, record the engine versions, correctness criteria, failures, host conditions and measurement method.

Example commit message:

~~~text
Preserve top-level await evaluation order

Resolve dynamic imports from V8's evaluation reactions so dependent imports
complete in the expected order after a shared microtask checkpoint.

Tested with the pinned module cases and the native module fixture suite.
~~~

Use a GitHub issue for bug reports and feature proposals. Include the Rook revision, macOS version, command, expected output and actual output. For security reports, follow [SECURITY.md](SECURITY.md).
