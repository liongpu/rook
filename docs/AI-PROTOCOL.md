# Local AI protocol (native agent and MCP transport)

Start `rook agent`. The native MCP adapter `rook mcp` exposes the same broker
operations as twenty-two tools; see [MCP.md](MCP.md) for initialization/schemas/errors. This is a trusted local-client stdin/stdout API, with no TCP
listener. Website content has no access to the transport. Each newline-terminated
UTF-8 JSON frame must fit 512 KiB, including newline. Unknown fields are rejected.
Oversized/unterminated frames close the transport and reap sessions. EOF closes
all workers. Calls are sequential across at most four live sessions.

```json
{"id":1,"method":"session.create","params":{}}
```

Success: `{"id":1,"ok":true,"result":{"session":"<run-id>-s1"}}`.
IDs are unsigned 64-bit integers. Parameters must be objects. Error replies have
`ok:false` and either `error`, or `result.page.error` for execution failures.
Malformed JSON/schema errors use `id:null`. If `page.realm_valid` is true after
a native target/revision rejection, request a fresh snapshot and continue. Script,
resource-budget or deadline errors invalidate the realm; navigate/load to recover.
Transport failure requires a new session.

| Method | Required params | Result |
| --- | --- | --- |
| session.create | none | unique session ID, or initial page response if `url` is supplied |
| session.close | session | closed identifier; kills/reaps worker |
| navigate | session, url | fetch a document of up to 1 MiB via the HTTP/HTTPS broker, fresh isolate, snapshot |
| open_frame | parent session as session, current iframe ref; optional capture_snapshot | isolated child session with page response and parent_session |
| history | session; optional delta and capture_snapshot | inspect retained documents, or reopen a GET entry with a fresh isolate |
| load | session, html; optional url | inject up to 256 KiB of HTML from a trusted caller, fresh isolate |
| set_viewport | session, width, height | native virtual CSS viewport, each integer 1..16384; loaded session required |
| snapshot | session; optional cursor from the latest snapshot | semantic text and actionable elements, up to one slice per response |
| render_svg | session | page.result contains bounded passive SVG gzip+base64 metadata; see LAYOUT.md |
| evaluate | session, source | explicit trusted-client JS capability; string completion + snapshot |
| fill | session, ref, value | native-checked input/textarea fill, input/change events, snapshot |
| click | session, ref | native-checked DOM activation, snapshot or followed navigation |
| focus | session, ref | native HTML focus, untrusted focus events, snapshot |
| press_key | session, key, ref?, modifiers? | printable/control key, untrusted keyboard/input events and native edit/default checks |
| type_text | session, ref, text | type at most 4096 UTF-8 bytes/1024 scalars into a native editable text control |
| select_text | session, ref, start, end; optional direction | set a UTF-16 selection, default direction none |
| extract | session, selector | JSON-array string of matched textContent in page.result + snapshot |
| wait | session, selector; optional timeout_ms (default 1000, max 2000) | condition_met + snapshot |

Use `ref` as a JSON key, not a selector. Page responses contain `session`,
`document`, `snapshot_epoch`, native `viewport`, `page` (runtime metadata/snapshot) and `navigations`
(page-requested URLs actually attempted in that call). Snapshot nodes include
`id`, `ref`, tag, native `namespace` URI (or null), text, selected null-namespace
attributes and input value, optional native selection/focused/checked state. Native HTML identity is required for form fill and
link navigation; forged page namespace properties/prototypes grant no authority.
Password values and selection positions are
redacted using actual null-namespace type identity. Explicit evaluate can read page data and is granted only
to this trusted client. Snapshot text remains DOM semantics. Geometry/paint is an explicit separate operation; snapshot refs/clicks do not assert pixel visibility.

Refs are scoped to broker run, session, document generation, DOM revision and
snapshot epoch. They expire at the next page operation/response, even if an
operation only reads. A rejected foreign/stale ref does not mutate the page.
Use the latest returned snapshot for the next action. Native Rust checks revision,
connection, disabled/hidden/inert/template/fieldset ancestors and fill type/readonly constraints
again immediately before the event call. Node IDs alone are not API refs.

Set `capture_snapshot:false` on `session.create` with `url`, `navigate` or `evaluate` to skip constructing
the snapshot for that call, including any navigation it triggers. The default
is true. Document completion and evaluation metadata still return. Refs and
cursors still expire. Use `snapshot` to request fresh refs.

Call `history` with the session ID to inspect the retained document count, the
zero-based cursor and `available_deltas`. Send `delta:-1` to go back or `delta:1`
to go forward when that offset is available. Traversal reopens the GET address
through the network broker and returns a normal page response plus `history`.
It also accepts `capture_snapshot:false`. See [document history](HISTORY.md#ai-document-history).

Sessions load eligible iframes unless created with `automatic_frames:false`.
Use `open_frame` to access an iframe from the latest parent snapshot. The
returned child session owns its refs, viewport and document history. Use the
child session ID for HTTP/HTTPS navigation within the iframe.
[Isolated iframe sessions](IFRAME-SESSIONS.md).

A page operation that includes a snapshot starts at its first slice. When
`page.snapshot.next_cursor` is present, call `snapshot` with that cursor in
the same session for the next slice in DOM order. Each successful continuation
advances the epoch and publishes its own refs. Use the current slice's refs
before advancing. A replayed or foreign cursor is rejected. A DOM revision
change, including an idle timer, requires a fresh snapshot without a cursor.

Each slice has at most 512 elements and a separate 112 KiB escaped node budget
before broker refs and framing. The first slice includes the normalized
semantic text excerpt, capped at 64 KiB of UTF-8 and 256 KiB after JSON-in-text
escaping. `text_truncated` marks a clipped excerpt. Additional slices carry
element snippets and have an empty page text field. Use selector extraction for
specific text. Titles are capped at 4 KiB with `title_truncated` when clipped.
Element snippets scan at most 16 KiB of source text and emit at most 160
Unicode scalars. The document body and DOM have independent limits.

Check the fixture and optional public read-only pages with a locally built pair.

```sh
sh scripts/build.sh
python3 scripts/check_snapshot_paging.py target/release/rook --live --output target/snapshot-paging.json
```

With `url` set, `session.create` starts the guarded worker and overlaps its
preparation with the initial fetch. The broker publishes the session only after
successful navigation. Pass `scripting_enabled:false` to set that session's
HTML scripting flag. Without a URL the call returns an empty session as usual.

Navigation attempts invalidate the prior document before networking. A failed
navigation leaves an existing session unloaded. Link activation/location/form requests go through the same
broker URL/DNS/IP/TLS/redirect checks, with at most four automatic navigations per
call. Every document gets a fresh isolate. Cookie jars and Web Storage belong
to each session. Classic blocking scripts use a broker handshake; async/dynamic script IO
uses bounded private event frames and a shared network pool. Load waits for the
document load event before publishing the final snapshot. Snapshot/evaluate return only after the loader
completes, never an intermediate parser pause; failures/unsupported features are
reported in warnings or errors. See RESOURCE-LOADING.md for policy/limits.

Public navigation accepts HTTP/HTTPS on ports 80/443, rejects URL credentials and
non-public destinations, checks all DNS answers, pins approved addresses and
revalidates each redirect. Owned localhost fixtures require an explicit CLI
capability, for example `rook agent --allow-loopback-origin http://127.0.0.1:8080`.
This grants exactly that origin, not localhost DNS aliases or LAN/private networks.
Client `load.url` is about:blank or an HTTP/HTTPS metadata URL; it grants no file
or network access. The broker checks any resulting navigation independently.

Wait means selector presence, including hidden nodes; `condition_met:false` is a
normal timeout, not a transport/execution error. Wait is one bounded worker
command. The worker event loop handles timer/script IO while the client is idle,
and rechecks the native selector after relevant tasks. A DOM/value/selection/focus mutation rejects an
old ref; no broker polling is required. Fetch Request/body/headers/preflight promises also run during idle and wait. See FETCH.md for bounds and document-local permission cache. XHR/streams/cookies/full Fetch remain pending.
Fill/click/focus/press_key/type_text/select_text generate untrusted DOM events. Focus/keyboard has a
bounded subset, described in [INTERACTION.md](INTERACTION.md). Full layout/physical hit testing,
email/numeric input models, IME/Tab/modifiers, complete form validation/file picking
and trusted gestures remain pending. Native text controls are described in
[TEXT-CONTROLS.md](TEXT-CONTROLS.md). Native scalar GET/POST forms and limits:
[FORMS.md](FORMS.md).

Run the complete workflow in [examples/agent.py](../examples/agent.py): create,
load, obtain ref, fill, use fresh button ref, click, extract, close. It prints
`Hello Rook`. No external service or model SDK is required to exercise the API.

Idle navigation intent is retained. Until the next API call, the broker does not
fetch that destination automatically. Native execution skips source/actions on
the departing document; page.interrupted_by_navigation reports this across the
followed chain. The client must obtain refs from the destination response before
acting. Pending old-generation script jobs are canceled/discarded at navigation.
Idle console/errors are buffered with bounds and delivered by a subsequent call;
there are no unsolicited public API response lines. Private worker replies carry
monotonic request IDs; resource events use document generation and token credits.

HTML string mutations update native revisions too. A ref retained across an idle
innerHTML replacement is rejected; request a fresh snapshot and use its refs.
Fragment/template support and its bounds are described in [FRAGMENTS.md](FRAGMENTS.md).

Module static/dynamic imports now execute through the same worker/IO/event loop.
Navigation waits for the document's script-loading lifecycle, not arbitrary TLA
promises. Use wait on a task DOM predicate for async module work. Per-realm maps,
late-reply cancellation, native CORS and prototype budgets are in MODULES.md.

Native PNG controller methods0.28: render_png(session) returns captured metadata;
read_png(session,frame,offset,length1..32768) returns bounded base64 chunks;
click_at(session,frame,x,y) activates a current native hit after frame/revision and
bounds validation. Captures are immutable, replace the previous frame and revoke
on navigation/close. These are trusted-controller operations; page pixel readback
remains absent. Coordinates are1dppx CSS pixels. See RASTER.md for limits.

Native scroll0.29: `scroll(session,x,y,ref?,relative=false)` uses current root or a
current native element ref. Coordinates are finite, each within +/-10000000.
Returns native scroll metrics and fresh refs. Effective camera changes invalidate
old-frame activation while immutable reads remain available. See [SCROLL.md](SCROLL.md).

Checkpoint0.31 adds native current-focus Tab/Shift+Tab, per-press modifiers and
selection extension with CSS/native-identity guards. See [KEYBOARD-NAVIGATION.md](KEYBOARD-NAVIGATION.md)
for the actual API, Chrome transport configuration, lifetime bounds and remaining
focus/platform limitations. The full browser goal remains active.

Session creation accepts optional `scripting_enabled: false` (strict boolean,
default true), fixed until that isolated session closes. It controls HTML
noscript parsing and page script/handler execution independently of CSP. All
subsequent loads/navigations retain it. Trusted-client evaluate remains an
explicit capability. See [DOCUMENT-TREE.md](DOCUMENT-TREE.md).
