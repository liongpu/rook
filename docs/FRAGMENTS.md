# Rust fragment DOM checkpoint 0.7

The browser now stages HTML fragments in an original Rust arena, then commits
the new nodes after validating allocation, depth and insertion bounds. This is
still a bounded HTML subset, not full HTML5/WebIDL conformance.

## Available APIs

- Element.innerHTML and outerHTML getters/setters; insertAdjacentHTML at all
  four positions with ASCII case-insensitive position matching.
- Node.insertBefore and DocumentFragment insertion: children move in order,
  the fragment stays detached and becomes empty, and existing node identity and
  listeners survive adjacent insertion. Invalid insertions validate before moving.
- document.createDocumentFragment(), new DocumentFragment(), template.content
  and HTMLTemplateElement wrappers. Template content is outside the normal child
  tree: document queries/snapshots do not expose it until nodes are moved out.
- Fragment contexts for ordinary HTML, common table rows/cells/groups/columns,
  foster text, select/option/optgroup, templates, raw text and RCDATA. HTML context
  supplies head/body wrappers. Raw contexts have no appropriate closing-tag token;
  initial textarea/title content decodes references while script/style stays raw.
- Iterative serialization preserves attribute insertion order and escapes text/
  attributes, handling void/raw elements and template content separately.
- Native removeChild checks parent identity without calling page-overridden
  properties/methods. Null and undefined follow the HTML setters' distinct string
  conversion rules.
- Native insertion/position errors produce DOMException names/codes; Fetch abort
  and DOM methods share the same constructor. Unknown names do not use prototype
  property lookup for their code.

Implemented behavior is checked against the [HTML fragment algorithm](https://html.spec.whatwg.org/multipage/parsing.html#html-fragment-parsing-algorithm)
and [dynamic markup APIs](https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#the-insertadjacenthtml()-method),
plus an installed Chrome output oracle. A matched corpus is not complete WPT.

## Script and policy behavior

Script elements parsed by these HTML string APIs carry a persistent native inert
flag. Removal, reinsertion, text/src changes and fragment moves do not activate
those scripts. They consume DOM bounds, not executable script/network credits.
Inline event-handler attributes remain available when policy permits: these APIs
are not sanitizers or Trusted Types enforcement.

Setting the contents of a separately created script supplies its source; it does
not mark the script element itself inert. A dynamically created HTML script moved out
of a DocumentFragment can execute normally. Full-document parser template scripts
can also prepare when their contents are moved into the connected document. All
normal script/source/CORS/SRI/sandbox bounds still apply.

Document-only head/body/html tokens cannot escape the full parser's template
stack or mutate the live document root. CSP metadata inside template contents
does not affect the active parser. On
connection, inserted metadata applies Rook's existing conservative policy before
script preparation; string code generation is disabled as well. This overblocks
some policies and does not implement full directives, Trusted Types or CSP audit.

## Resource and state bounds

| Bound | Value |
| --- | --- |
| Public DOM bridge HTML argument | 64 KiB UTF-8 |
| Library fragment source | 256 KiB |
| Document arena | 4,096 total nodes, including detached nodes and template fragments |
| Cumulative strings | 4 MiB, including attribute-order names |
| Depth | 128 with template-host links included in mutation checks |
| Serialized HTML / bridge JSON result | 256 KiB each; JSON escaping can hit the bridge bound first |

Failed fragment parse/import bounds leave the live tree, node count and revision
unchanged in the library. Budget failures in the worker invalidate the realm;
recover with a fresh load. Old nodes are detached rather than recycled, so JS
references remain valid objects and their IDs cannot become different nodes.
Changes increment the native revision: an AI ref held across an idle HTML
replacement is rejected before action, then a new snapshot permits recovery.

## Remaining semantics and security gates

SVG/MathML fragment contexts are implemented in the bounded 0.10 subset; see
[NAMESPACES.md](NAMESPACES.md). Foreign scripts/render/XML documents remain absent. Complete
HTML5 tokenization/insertion modes/adoption agency, malformed-markup
recovery, full namespace/WebIDL behavior, form association, custom elements, shadow DOM and template
owner-document/adoption semantics remain incomplete. The incremental full-document
parser does not yet have all the fragment builder's table behavior. DOMParser,
Range, importNode, MutationObserver and full WebIDL remain open. See
[SHADOW-DOM.md](SHADOW-DOM.md) for later shadow root, clone and adoption
coverage.

No CSS/layout/render/physical hit testing is provided by this work. VM/native/
ArrayBuffer/RSS/CPU hard limits, heap sandbox build, sustained fuzz/sanitizers,
independent review and release gates are still pending.

## Reproduce

```sh
sh scripts/cargo.sh test -p rook-dom --locked
python3 scripts/check_fragments.py artifacts/rook --chrome
```

The corpus has 60 standard-facing cases checked on Rook and fresh-profile Chrome,
plus two Rook-specific stale-ref/quota recovery checks. Inert-script fixtures must
make zero requests to the owned probe endpoint. Reports retain corpus/harness and
binary hashes. Rust tests additionally cover atomic failure, template cycles,
combined target depth, ordering and 1,000 malformed Unicode fragment samples and maximum-size unterminated entity
runs. Entity lookahead is bounded so ampersand runs do not scan every remaining
suffix;
this is smoke coverage, not sustained fuzzing or a security audit.

Character references now share the complete pinned HTML table/decoder in 0.11;
see [HTML-ENTITIES.md](HTML-ENTITIES.md). This does not complete tokenization.
