# Native scalar forms: checkpoint 0.15

Rook owns form association, values/checkedness/selection, required/custom validity,
entry construction and HTTP serialization in Rust. Native AI click or Enter can
submit through the existing broker and create a fresh document/realm. FormData,
SubmitEvent and FormDataEvent wrappers use private slots. This is a bounded form
subset, not full HTML5, WebIDL, constraint validation or platform behavior.

## Association and current state

Controls use their actual HTML namespace and null-namespace attributes. The form
owner follows a connected form attribute and the first element with that ID in
tree order, or the nearest ancestor form. Detached controls use ancestor forms.
External controls, repeated names and document order are retained. Native queries
recompute from current topology, so changing IDs/owners/ancestors is observed.
Parser-specific historical form associations and custom elements are pending.

HTMLFormElement exposes elements/length, action/method/enctype/encoding/noValidate,
submit/requestSubmit/reset/checkValidity/reportValidity. Form collections are
current snapshots with item(), not live HTMLFormControlsCollection/RadioNodeList,
named property access or method shadowing. Input/button/select/textarea expose
form. Select/option wrappers have current value/selected/selectedIndex/options,
selectedOptions and defaultSelected. Input checked/defaultChecked and native
checkbox/radio activation update Rust state, including canceled preactivation.
Radio membership is keyed by tree, owner and nonempty name. Aggregate validation
and entries use one bounded owner/group index to avoid nested group rescans.
Dynamic option/radio moves and every selectedness/dirtiness edge are not proven
conformant; HTML type-switch/value sanitization still has specialized-model gaps.

## Submission, events and data

Click dispatches before the default action and respects cancellation. Submit
buttons use current native type/owner after handlers. Enter can activate the first
associated submit button, or submit a form with its single implicit field. Native
availability remains conservative for hidden/inert/fieldset focus; no rendered
hit testing, trusted gesture or layout semantics is claimed.

requestSubmit validates a provided submitter, performs the supported interactive
validation and sends a bubbling/cancelable SubmitEvent with private submitter.
Recursive requestSubmit calls during submission events are ignored. A canceled
submit or invalid control prevents that submission. submit bypasses validation
and the submit event. Both construct an entry list and fire bubbling formdata;
handlers can change scalar FormData. Recursive construction is rejected. Rust
rechecks the connected form, submitter identity/owner, action/target and bounds
after callbacks. Reset is cancelable, restores values/checks/options and retains
custom validity. Reset does not send input/change events.

Entries include enabled named inputs/textarea, selected enabled options, checked
checkboxes/radios and the chosen submitter. Readonly and hidden inputs can be sent;
disabled controls and disabled fieldsets except their first legend are excluded.
Datalist descendants are skipped. New FormData(form) uses UTF-8 for hidden
_charset_; actual submission uses the selected output charset (ENCODING.md). Repeated
names stay ordered. Script value/checked/selection mutations are authoritative;
page-defined getters, form methods or constructors do not replace the native
controller path. FormData scalar strings replace isolated surrogates with U+FFFD.

GET replaces the action query with entries encoded using the selected form
output charset. Trusted character documents default to UTF-8. POST supports
application/x-www-form-urlencoded, text/plain and scalar multipart/form-data.
Names and values receive CRLF normalization at encoding time. Multipart field
names escape CR/LF/quotes; each body gets 128 random boundary bits from the already
allowed OS entropy source, plus a collision check against every field. Boundaries
and full bodies are not assumed identical across engines.

The broker accepts only GET/POST form metadata, a fixed Content-Type allowlist,
bounded body and the actual broker-tracked source origin. It accepts no arbitrary
headers, credentials, files or executable paths from a page. POST sends Origin;
cross-origin redirects taint it to null. 301/302/303 rewrite POST to GET and drop
the body/Content-Type; 307/308 retain it. Every destination still passes the same
URL/port/credential/DNS/IP/peer/TLS/redirect/deadline/body checks. Direct HTTPS form
downgrades are conservatively blocked as well as downgrade redirects. No CORS
read permission is conferred by a navigation. No cookies/storage/credential jar,
referrer model, history or browsing-context support is added here.

## Bounds, validation and explicit gaps

Entry lists cap at 1,024 scalar pairs and 64 KiB total UTF-8 names/values. Encoded
POST bodies cap at 256 KiB; navigation URLs retain the 4,096-byte broker cap.
FormData methods also bound transient scalar counts/code units; Rust enforces the
UTF-8 cap before sending. Existing DOM, script deadline, IPC and worker sandbox
bounds remain. These are prototype bounds, not hard process RSS/native/CPU caps.

Validity implements required/valueMissing and setCustomValidity/customError,
with native willValidate barring and cancelable nonbubbling invalid events.
Readonly, disabled/fieldset and datalist state are checked. Other validity flags
currently return false: typeMismatch, pattern, user min/max length, numeric range/
step/badInput need their full models. Validation UI/localized messages and full
ValidityState/WebIDL semantics remain. Do not use this subset as server validation.

Successful named file entries, image submit coordinates, dirname/directionality,
dialog submission and targets needing other browsing contexts fail explicitly.
Scalar multipart works; File/Blob/upload/picker support remains. CSP/script-blocked
documents conservatively block form navigation rather than implementing form-action.
FormData supports scalar strings and now integrates with bounded Fetch Request bodies (0.16). A
FormData constructor/method is not a new network capability. Bulk typing remains
one controller task; complete planned-navigation/event/microtask scheduling and
per-platform default behavior remain open.

## Verification and comparison

Use scripts/check_forms.py for the owned DOM/FormData/validation corpus on native
MCP and fresh-context Chrome. The datalist entry case follows the standard skip;
Chrome 159 was observed retaining the descendant input in the DOM and including
its entry. Another reference difference retains the HTML radio dirty-flag model:
removing/readding checked after a different radio is selected restores the native
clean default, whereas observed Chrome leaves it unchecked. Same-presence boolean
attribute writes do not restore state. Both differences are explicit, not shared
outputs.

scripts/check_form_navigation.py captures actual local requests from both Rook
and Chrome for GET/POST encodings, redirects and origins. Native-only negative
checks cover cancellation/detachment, overridden page APIs, changed owner,
SSRF/downgrade, quotas, deadline/recovery and large radio validation. Public POST
and user profiles are never used by these checks. These owned cases are not WPT,
sustained fuzz, a security audit or whole-browser equivalence.

The warm native-form-post profile uses each engine's actual tools and default
submission. The fixture server verifies method, Content-Type, Origin, ordered
fields and fresh-document output. No evaluator submission workaround is used;
a semantic mismatch disables all comparative metrics. See retained benchmark
reports for whether the pinned Obscura binary passes this profile and the actual
latency/CPU/RSS/rate results. No overall browser win follows from a scoped profile.

References: [HTML form infrastructure](https://html.spec.whatwg.org/multipage/form-control-infrastructure.html),
[Fetch redirects](https://fetch.spec.whatwg.org/#http-redirect-fetch).

Checkpoint0.36 adds native-backed live form/radio/select collections and bounded
option mutations. See [FORM-COLLECTIONS.md](FORM-COLLECTIONS.md) for exact scope,
Chrome reference differences and actual HTTP AI workflow. Legacy form element
named/index access and past names are still open.
