# Native tag, comment and script tokenization0.44

Original Rust scans now recover malformed tags and comments in both document
and fragment parsing. Tag/attribute states retain ASCII-only name folding, source
attribute order, first duplicate values, quoted/unquoted references and literal
characters that are parse errors but still belong in names/values. An incomplete
tag at EOF is discarded. An unexpected slash resumes attribute processing;
only a slash immediately followed by > sets self-closing. HTML whitespace uses
the five specified characters, including a vertical tab remaining literal.
Name/attribute count limits are checked independently of syntax recovery.

Comment states handle abrupt empty closes, nested markup, --!>, end dashes/bangs,
NULL replacement and EOF. Unknown declarations and invalid end-tag starts form
bogus comments; a dangling </ remains text. The reserved xml PI spelling has the
legacy bogus-comment result covered by the pinned corpus. General modern HTML
processing instructions and native ProcessingInstruction nodes remain open.
This does not claim every tokenization state, error location/API or HTML5 mode.
The implementation follows the [HTML tokenization rules](https://html.spec.whatwg.org/multipage/parsing.html#tokenization)
without embedding an external HTML engine or upstream parser implementation.

RAWTEXT/RCDATA/plaintext preserve unclosed content through EOF. Script scanning
tracks HTML escape and double-escape transitions: a </script> inside a double
escaped region exits that region rather than prematurely ending the script.
Raw NULL becomes U+FFFD; RCDATA decodes references, other raw text retains them.
Appropriate end names require an HTML whitespace/slash/> delimiter. The host
still owns script scheduling/policy and doesn't execute a script abandoned at EOF.
Fragment-created scripts retain native inert flags after recovery.

Fragment input no longer globally substitutes NULL. HTML character data ignores
NULL, while foreign/raw/comment/name/value contexts replace it as prescribed.
HTML NULL is filtered before formatting reconstruction; leading NBSP/vertical
tab are retained as text. Fragment raw contexts keep their existing context-only
rules. Complete insertion-mode and leading-newline/EOF/lifecycle/encoding behavior
remain separate work, with the full HTML5 goal still active.

A parser-only native attribute insertion path accepts tokenizer-produced names
such as =foo. It does not loosen public setAttribute validation. Existing style,
form ownership/name repair, native policy, namespace and allocation hooks remain
in that path. Every scan advances input or changes state before reconsumption;
ignored tokens use an iterative loop. Raw scans retain byte positions only at
valid UTF8 text boundaries. No unsafe callback or IO authority was added.

The entire unmodified16-case WPT comments01.dat corpus is pinned at revision
34606f66d07b707f636765459aa6a9cf2ec165c1 in build/tokenizer-tests.json under the
existing BSD notice. The original runner uses actual HTTP and disposable Chrome
contexts for exact document-tree outputs, with upstream parse-error metadata
retained.71 owned contracts cover tag/comment/EOF, name/value/reference rules,
NULL contexts, raw boundaries and actual script execution, document/fragment
behavior and128-unique-then-duplicate attributes. All87 outputs are shared;
these are not the upstream harness or full WPT/HTML5/processing-instruction proof.

Six native units plus the pinned tree unit include5000 deterministic malformed
samples, EOF/recovery cases, contextual NULL, duplicate/resource limits,
atomic fragment rejection and raw-script ghost-node exclusion.18 actual MCP
probes check script execution/EOF, native snapshots, comment/incomplete-tag no-IO,
fragment inertness, stale refs, poisoned public getters, session isolation and
separate tag-name/attribute-name/attribute-count quotas with fresh-document recovery.
The owned examples/tokenizer.py AI fill/click workflow requires a double-escaped
script to execute correctly and no ghost input to exist, then verifies exact
POST person=Rook&go=yes and Hello Rook receipt. Cold/warm/A-B/PNG remain separate.

Bounds remain256KiB HTML,256-byte names,128 unique attributes,8192 nodes,
depth128 and4MiB cumulative DOM accounting, alongside existing traversal/IPC/V8/
output/deadline limits. Duplicate attributes at128 unique entries are discarded,
not charged as a new attribute. These are accounting/progress bounds; hard native
CPU/RSS, sustained fuzz/sanitizers/audit and production release gates are pending.
Global UTF16, full processing instructions/encoding/HTML5/insertion/EOF semantics,
frames/origins/scheduler, full layout/platform and signed updates remain required.
