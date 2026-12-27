# Native-backed collections: checkpoint 0.35

`Node.childNodes` is a live, same-object NodeList; ParentNode `children` is a live,
same-object HTMLCollection. `querySelectorAll` returns a new static NodeList, so
retaining its result preserves node identities after mutation/removal. Built-in
labelable controls expose live same-object `labels`; hidden inputs return null,
while an earlier retained list becomes empty and revives when the input changes
back to a labelable type. Label association/indexing remains native Rust.

NodeList has indexed reads, unsigned-long `item`, and the actual generic Array
`forEach`/keys/values/entries iterator aliases. HTMLCollection provides indexed
reads/item, namedItem, named properties and iteration without Array-only methods.
Children/name membership, ID/HTML-name namespace handling and label associations
come from current native tree identity/revision. Native parent/sibling edge reads
do not depend on public childNodes/children getters. Named metadata is lazy, so
ordinary length/index iteration does not allocate a name table.

The JavaScript facade retains only bounded native node-ID views. It uses private
captured intrinsics and WeakMaps, protects readonly indices/names, and refuses
preventExtensions so live indices cannot violate Proxy invariants. Expando and
prototype behavior remains separate from native authority. Out-of-range/empty
reads check length before accessing private arrays; Array.prototype numeric
properties cannot supply fake nodes. AI snapshots/actions still use Rust identity,
refs/revisions and availability checks, independently of page-owned collections.

Per document: 16,384 collection creations; 1,048,576 initial/static ID entries;
4,194,304 charged native traversal visits; 128 KiB unique name bytes per named
read. Label indexing is cached by native document/revision/root and rebuilt once
per changed tree. Native node/depth/DOM/selector, V8 heap/deadline and output bounds
remain independent. Actual MCP tests exceed each collection budget across small
calls and check fresh-document/session recovery. These are accounting limits,
not hard OS/native CPU/RSS/intermediate-allocation isolation guarantees.

The [DOM collection rules](https://dom.spec.whatwg.org/#old-style-collections)
and [HTML label rules](https://html.spec.whatwg.org/multipage/forms.html#the-label-element)
are compared separately with code-pinned Chrome159. Three readonly Reflect write/
define operations return false in this Proxy facade while Chrome reports true
without changing the readonly value. Rook follows DOM first ID-or-HTML-name tree
order for namedItem and HTML same-tree association in a detached fragment;
Chrome159 differs on the two owned cases. These five declared differences are
retained with each engine's actual result; they are not shared-output parity.
Strict readonly writes fail and preserve values in both engines.

The owned HTTP example retains live child/element/label views and a static button
query, then mutates the form from an actual timer. AI waits for the new state,
clicks the newly added submit button and verifies the actual POST body/response:
`python3 examples/live_collection.py artifacts/rook`.

Checkpoint0.36 adds [form/radio/select collections](FORM-COLLECTIONS.md) and
corrects private wrapper construction through mutable public superclass chains.

Still open: full legacy-platform internal methods/WebIDL, all DOM collections,
legacy form element named properties/past names, full meter/output/
progress interfaces beyond label-list bindings, custom element internals/shadow
roots/accessibility, adoption across documents and sustained fuzz/audit/platform
work. This checkpoint does not claim complete browser/Chrome compatibility or a
collection-specific performance win. The full browser goal stays active.
