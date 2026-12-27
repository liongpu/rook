# HTML character references and V8 background pool: checkpoint 0.11

The original Rust decoder now uses all **2,231 WHATWG entity spellings**,
including the 106 legacy names without a semicolon and names yielding two
Unicode code points. Named matches use the longest case-sensitive prefix;
attribute ambiguity preserves a legacy name before ASCII alphanumerics or '='.
Numeric references accept decimal/hex and omitted semicolons, consume all
digits, replace invalid Unicode scalars/null and apply the HTML C1 mapping.
Noncharacters and unmapped controls remain their specified code points.
Source: [HTML character-reference states](https://html.spec.whatwg.org/multipage/parsing.html#character-reference-state).

Data, RCDATA and attribute contexts are distinct. RAWTEXT, script text, comments
and foreign CDATA retain literal ampersands. DOM setters for text and attribute
values do not parse entities. This is not a sanitizer, full tokenizer or XML
decoder. Other tokenization/insertion-mode and encoding gaps remain open.

## Static data, bounds and provenance

The sorted table is generated deterministically from the retained
[official JSON](https://html.spec.whatwg.org/entities.json). Build metadata pins
its 145,897 bytes and SHA-256
`d741d877ac77c4194c4ad526b5b4a19aef8dfe411ab840a466891cdbb9f362e6`.
There is no network fetch, JSON parse, map construction or candidate-string
allocation at runtime. Prefix search narrows a static sorted range and reads at
most 32 name bytes per ampersand. Numeric scanning is linear and saturating;
overflow never wraps into a valid code point. Existing HTML/DOM/output budgets
still apply, including the size of decoded strings.

The build wrapper verifies the pinned source and exact generated table before
Cargo runs. Checks use explicit failure branches, including under Python -O.
An isolated-copy probe accepts valid inputs and rejects same-size source tampering
and changed generated Rust under -O; see entities-build.json. This verifies
input/table consistency; release signing and updates remain separate gates.

Source data, generated table, generator and manifest are fingerprinted in the
retained A/B and Obscura measurements. The table uses BSD-3-Clause for material
incorporated into source code under
[WHATWG policy 7.1.1](https://whatwg.org/ipr-policy#7.1.1.-living-standards-and-review-drafts).
Attribution and full license text are retained; complete release notices remain
a broader open gate.

```sh
python3 scripts/generate_entities.py --check
python3 scripts/check_fragments.py artifacts/rook --chrome --corpus benchmarks/html-entities.json --skip-extra --output reports/latest/entities-correctness.json
python3 scripts/check_entities.py artifacts/rook
```

## Verified scope

Eight Rust tests cover all pinned names in document text and attributes, 424
ambiguous legacy attribute suffixes, numeric/longest-match rules, fragment and
raw/RCDATA/CDATA contexts, maximum-size adversarial input and 1,000 malformed
Unicode samples. Forty-three owned Web API corpus cases match installed Chrome,
including batches containing every name across fragment text/attributes/RCDATA/
SVG. Fifteen real worker/broker probes cover decoded script URL/CSP/handler,
encoded-markup inertness, denied private-address navigation, realm reset and
stale refs across idle fragment mutation. Only /allowed.js reaches that server.
These are bounded tests and an owned output oracle, not WPT, sustained fuzzing
or evidence of complete browser/security parity.

## V8 background job pool

The protected default V8 platform now requests two background workers per OS
worker instead of the processor-based automatic default. This keeps concurrent
V8 background work available. No single-threaded/unprotected platform or relaxed
OS sandbox is used. The parameter controls background jobs, not total browser
threads or an OS CPU quota. API source:
[Rusty V8 v158.1.0 platform](https://github.com/denoland/rusty_v8/blob/v158.1.0/src/platform.rs).

The same-run version A/B records idle process thread topology separately from
timing, and adds fresh realm load in already-warm workers. Cold CLI and two warm
DOM profiles remain separate. See [BENCHMARKS.vi.md](BENCHMARKS.vi.md) for actual
numbers and all regressions; a smaller pool alone is not proof of overall speed,
memory or security superiority.
