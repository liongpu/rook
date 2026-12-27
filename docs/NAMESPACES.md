# Namespace and foreign-content checkpoint 0.10

Rook stores element namespace, prefix and local name in its Rust arena. Ordered
attributes have independent namespace/local/qualified-name identity, allowing
equal qualified names in different namespaces. Common URIs use enum variants;
custom URIs and all metadata still count toward the cumulative DOM budget.

## Parsing and JavaScript surface

The document and fragment builders share SVG/MathML foreign-content decisions:
case adjustment, self-closing syntax, CDATA, foreign breakouts, SVG HTML
integration points, MathML text integration points and annotation-xml encoding.
innerHTML, outerHTML and insertAdjacentHTML use the actual native context.
HTML void/raw-text behavior applies only in the HTML namespace; fragment scripts
retain their inert flag. This remains a bounded parser, not complete HTML5.

V8 bindings expose createElementNS, namespaceURI, prefix, localName,
get/set/remove/hasAttributeNS, getAttributeNames, lookupNamespaceURI and
lookupPrefix. HTMLElement, SVGElement and MathMLElement wrappers are selected
from immutable native identity. SVG className has SVGAnimatedString baseVal and
animVal; animations and specialized SVG element interfaces are absent.

Existing namespaced attributes retain their prefix when setAttributeNS changes
their value. getAttribute uses the qualified name; namespace APIs use namespace
and local name. HTML IDL properties, IDs/classes, script metadata, base URLs,
CSP and action targets use native element identity and null-namespace attributes.
Forged page properties or prototypes do not acquire HTML script/form authority.

Sources: [DOM namespace/attribute algorithms](https://dom.spec.whatwg.org/),
[HTML foreign-content parsing and serialization](https://html.spec.whatwg.org/multipage/parsing.html),
[HTML selector case rules](https://html.spec.whatwg.org/multipage/semantics-other.html#case-sensitivity-of-selectors),
[SVGAnimatedString](https://www.w3.org/TR/SVG2/types.html#InterfaceSVGAnimatedString).

## Correctness and authority evidence

The owned corpus has **48 Rook standard expected outputs**. Google Chrome
159.0.8154.58 shares 46; two recorded reference differences are kept explicit:

- Prefixed SVG serialization: the HTML serializer specifies the SVG local name;
  installed Chrome retains the prefix.
- SVG type selectors: non-HTML local names compare using original selector
  case; installed Chrome also matches lowercase lineargradient.

Both reports retain standard_expected and matches_standard_expected. Neither
divergent case is used as a benchmark performance task. This is an owned output
oracle, not WPT or comprehensive conformance evidence.

Ten Rust tests cover namespace identity, integration points, validation,
128-attribute atomic limits, snapshot metadata bounds, topology and 1,000
malformed foreign fragments. Twenty-two real worker/broker checks cover forged
prototypes, blocked SVG/custom scripts, namespaced src/href/CSP/base isolation,
native fill target rejection, stale refs and quota failure/recovery. Only the
two intended /allowed.js and /safe.json requests reach the local test server.
This is bounded adversarial smoke, not sustained fuzzing or a security audit.

The 13th equal-output benchmark task builds SVG/MathML fragments and reads their
namespace identities. Its output also matches Chrome. Live Example Domain now
passes the SVG fragment operation that failed at 0.9; live warnings still record
partial HTML5 support. No broad website compatibility claim follows.

```sh
python3 scripts/check_fragments.py artifacts/rook --chrome --corpus benchmarks/dom-namespaces.json --skip-extra --output reports/latest/namespaces-correctness.json
python3 scripts/check_namespaces.py artifacts/rook
```

## Remaining scope

Foreign SVG/custom-namespace scripts are explicitly blocked with a warning;
there is no SVG script scheduler, full graphics/layout/render, animation,
SMIL, specialized SVG APIs or XML document parser. Static inline SVG/style/paint
now has a bounded native subset in [VECTORS.md](VECTORS.md). Attr/NamedNodeMap, complete
WebIDL/UTF-16, custom/shadow DOM, adoption/owner-document semantics, all HTML5
insertion modes/tokenization and WPT coverage remain incomplete. The complete
character-reference table/decoder was added in 0.11; see HTML-ENTITIES.md. Namespace URI
4,096-byte, API name 256-byte and 128-attribute limits are prototype policies.
DOM budgets count metadata and semantic snapshots bound its serialized output.
Hard native/ArrayBuffer/RSS/CPU quotas, heap sandbox source build, production
platforms, sanitizer/fuzz/audit and signed release/update gates remain open.
