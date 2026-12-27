# Native MCP stdio: checkpoint 0.24

Run `artifacts/rook mcp`. An AI client can launch it as a local MCP server;
there is no Python proxy, TCP listener or new page authority. The Rust adapter
calls the same session broker as `rook agent`, retaining sandbox workers,
navigation policy, budgets, native targets and ref expiry. Both APIs require
parameter objects; `[]` no longer passes Serde's empty-struct conversion.

Example client configuration:

```json
{"mcpServers":{"rook":{"command":"/path/to/rook/target/rook-stall-strict/release/rook","args":["mcp"]}}}
```

Launch arguments may include `--allow-loopback-origin http://127.0.0.1:PORT` for
an owned fixture origin. The default network policy still rejects private IPs.
Configuration format belongs to the chosen MCP client; no global client settings
are edited by Rook. Run `python3 examples/mcp.py artifacts/rook` for a local
session/load/fill/click/extract/close workflow that prints `Hello Rook`.

## Lifecycle and tool contract

Supported protocol versions are 2025-11-25 and 2024-11-05. Unknown requested
versions negotiate the newest version Rook supports. Send initialize, then
notifications/initialized before tools/list or tools/call. Ping works before
initialization; repeated initialize does not reset live sessions. Unknown
notifications are ignored; tool-call notifications never execute actions.

MCP references:
[lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle),
[tools and errors](https://modelcontextprotocol.io/specification/2025-11-25/server/tools),
[stdio transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports).

| Tool | Arguments |
| --- | --- |
| rook_session_create | optional url, scripting_enabled and automatic_frames (both default true), capture_snapshot (default true when a URL is supplied) |
| rook_session_close | session |
| rook_navigate | session, url; optional capture_snapshot (default true) |
| rook_open_frame | parent session as session, iframe ref; optional capture_snapshot (default true) |
| rook_history | session; optional delta (-63..63 excluding 0), capture_snapshot (default true for traversal) |
| rook_load | session, html; optional url or null |
| rook_set_viewport | session, width, height (integers 1..16384 CSS pixels) |
| rook_snapshot | session; optional cursor from page.snapshot.next_cursor |
| rook_render_svg | session; bounded passive SVG in page.result as gzip+base64 JSON |
| rook_evaluate | session, source; optional capture_snapshot (default true) |
| rook_click | session, ref |
| rook_fill | session, ref, value |
| rook_focus | session, ref |
| rook_press_key | session, key, ref?, modifiers? (current focus or explicit ref) |
| rook_type_text | session, ref, text (4096 UTF-8 bytes/1024 scalars) |
| rook_select_text | session, ref, start, end; optional direction none/forward/backward |
| rook_extract | session, selector |
| rook_wait | session, selector; optional timeout_ms, default 1000, maximum 2000 |

Tools return one TextContent containing the native result as serialized JSON.
Parse that text to obtain session IDs or page data. Execution/input-validation
failures use isError:true; malformed envelopes/argument containers and unknown
methods/tools use JSON-RPC errors. There is no structuredContent duplication.
Schemas disallow unknown native arguments and advertise actual limits.

Pass an HTTP/HTTPS `url` to `rook_session_create` to start an isolated session
and return its first page in one call. The result has the same page, viewport,
navigation and ref fields as `rook_navigate`. The broker can fetch while the
guarded worker starts. A failed initial navigation reaps the worker and returns
an error. With `url` omitted or `null`, the result is just the session ID.

Pass an iframe ref from the parent snapshot to `rook_open_frame` to reuse
its automatically loaded session or start it explicitly.
The result carries the child `session`, `parent_session` and child page. Use
the child session ID to read, act or navigate inside it. The parent's
embedding policy applies to child navigation and history traversal.
[Iframe support and boundaries](IFRAME-SESSIONS.md).

Call `rook_history` with only `session` to get `history.length`, `history.index`
and `history.available_deltas`. Pass an available negative or positive `delta`
to reopen that document through the broker. A successful traversal returns the
page and the updated cursor. Rook restores saved viewport scroll for the same
final URL when both documents use automatic restoration. [Document history semantics](HISTORY.md#ai-document-history).

Refs are session/document/revision/epoch scoped. Set `capture_snapshot:false`
on create with a URL, navigate or evaluate to keep page metadata while skipping DOM
snapshot construction. The option also applies to page-triggered navigations
during that call. Old refs and cursors expire as usual. Call `rook_snapshot`
to get fresh refs. A tool response
can include native page.realm_valid and page.error for recovery. CSP, timeout,
private-address navigation and resource failures retain their existing meanings.

When `page.snapshot.next_cursor` is present, pass it to `rook_snapshot`
in the same session to continue reading elements in document order. Only the
first slice includes the page text excerpt. Each slice has its own refs. Start
again without a cursor if a page action or DOM change invalidates it. See
[AI-PROTOCOL.md](AI-PROTOCOL.md) for slice and text limits.

Evaluation returns the existing string completion; arbitrary returned Promises
are not automatically awaited. Use bounded selector wait for asynchronous page
work. Snapshot/click are semantic DOM operations, with untrusted events and no
physical mouse/trusted-user-gesture claims. Geometry and passive SVG are a separate bounded subset in [LAYOUT.md](LAYOUT.md). See AI-PROTOCOL.md for full bounds.

## Framing and evidence

One UTF-8 JSON-RPC object per newline; request/response frames are at most
512 KiB including newline. IDs are integer or strings of at most 128 bytes.
Oversized/unterminated input and oversized escaped output close the transport
and reap sessions before exit. No partial oversized reply is emitted. JSON-in-
text escaping counts toward the same cap. Page console strings remain data.

Six Rust MCP tests cover lifecycle/version/IDs/schema/error separation, plus a
shared broker test for non-object parameters. Sixty-five real broker checks
cover the shared broker operations, native stale/foreign refs, four-session cap, native
transport authority, navigation/SSRF, execution recovery, console frame injection,
input/output framing and worker cleanup. Reports fingerprint harness and pair.
55 interaction checks cover focus/keyboard; 46 additional text-control checks
cover typing/selection, native Unicode/namespace/password state, refs, quotas,
deadlines and navigation recovery. 35 real Chrome CDP keyboard output cases and
34 selection API cases (one declared Chrome difference) are recorded separately.
See [INTERACTION.md](INTERACTION.md) for keys, defaults, native target authority
and explicit unsupported behavior. UTF-16/native editor bounds are in
[TEXT-CONTROLS.md](TEXT-CONTROLS.md). This is a bounded prototype subset, not MCP certification or a security audit.
No HTTP transport, subscriptions, cancellation/task execution, batches, resources,
prompts, sampling or server-initiated requests are advertised.

```sh
python3 scripts/check_mcp.py artifacts/rook
```

Native click/Enter can submit bounded scalar GET/POST forms through the broker.
Snapshots include native checkbox/radio checked state. Full constraints, files,
trusted gestures and browsing contexts remain; see [FORMS.md](FORMS.md).

Viewport state is native/session-local and persists across navigation. See [VIEWPORT.md](VIEWPORT.md) and run examples/viewport.py for real AI controls.

## Native PNG/frame input0.28

Nineteen native tools now include rook_render_png, rook_read_png and rook_click_at.
PNG metadata has an opaque session-bound frame handle; bytes are read in at most
32768-byte chunks. Immutable readback can finish after DOM mutation, while point
activation rejects an old revision. New capture/navigation/session close revokes
the handle. Point events are untrusted MouseEvent subset activation, not trusted
OS gestures. See [RASTER.md](RASTER.md) and scripts/png_capture.py.

Twenty tools0.29: `rook_scroll(session,x,y,ref?,relative=false)` adds native root
and nested scrolling. See [SCROLL.md](SCROLL.md) for returned metrics, frame epoch
checks, per-document bounds, Promise DOM APIs and unsupported directions/modes.

Checkpoint0.30 keeps20 tools. Existing render_png/click_at consume typed native
SVG scenes and precise shape hits, with no new page/IO authority. See VECTORS.md.

Checkpoint0.31 adds native current-focus Tab/Shift+Tab, per-press modifiers and
selection extension with CSS/native-identity guards. See [KEYBOARD-NAVIGATION.md](KEYBOARD-NAVIGATION.md)
for the actual API, Chrome transport configuration, lifetime bounds and remaining
focus/platform limitations. The full browser goal remains active.

Checkpoint0.32 adds native form value/state layout/paint, masked passwords,
clipped widget text and pointer focus/Space defaults. See [WIDGETS.md](WIDGETS.md)
for theme/configuration differences, bounds and still unsupported UI. This does
not complete widget/input/paint/platform/security or the full browser goal.

Checkpoint 0.33 adds current native label/control association and cancellable
semantic/point activation with native focus and interactive-descendant guards.
See [LABELS.md](LABELS.md) for actual reference/authority scope and missing APIs.
This does not complete web compatibility, accessibility, production isolation or
the full browser goal.

Checkpoint 0.35 adds native-backed live childNodes/children/labels and static
querySelectorAll NodeList/HTMLCollection views. See [COLLECTIONS.md](COLLECTIONS.md)
for native identity/traversal/allocation/name bounds, actual timer/HTTP workflow,
five explicit Chrome reference differences and remaining interface work.
This does not complete the full browser/security/platform goal.

Session creation accepts optional `scripting_enabled: false` (strict boolean,
default true), fixed until that isolated session closes. It controls HTML
noscript parsing and page script/handler execution independently of CSP. All
subsequent loads/navigations retain it. Trusted-client evaluate remains an
explicit capability. See [DOCUMENT-TREE.md](DOCUMENT-TREE.md).

## Interactive input during a tool call

With MCP 2025-11-25 a trusted client can advertise
`"capabilities":{"elicitation":{"form":{},"url":{}}}`. Keep reading stdout while
a tool call is outstanding. The next frame can be a server request with method
`elicitation/create`. Render its message in trusted client UI, show the destination,
let the user decline, and answer its own JSON-RPC ID. Wait for a separate result on
the original tool ID. A connection supports one live prompt. Ping and independent
sessions remain available. Cancel the original call with `notifications/cancelled`
when the user leaves. Rook sends a cancellation notification for the nested
elicitation ID when the original call is cancelled, the prompt expires, or a
browser command invalidates the target ref. Dismiss the prompt on that
notification. If the target expires or becomes unavailable, Rook also sends
the corresponding result on the original call ID. Late and duplicate responses
cannot fill a field. The permission expires after 120 seconds. The macOS stdio
loop wakes at expiration. Other transports check on the next input.

An initiating client can include `_meta.progressToken` alongside `name` and
`arguments` on either interactive tool. A supported string or integer token
gets a `notifications/progress` event before the elicitation when Rook
is waiting for consent. Use it to show a pending state in the agent UI.
The elicitation carries the schema or sign-in URL for the trusted host UI.
The progress event carries a fixed message and the supplied token.
Without a valid token the first frame remains the elicitation. See
[MCP progress](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/progress)
and [MCP cancellation](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/cancellation).

| Tool | When available | Inputs | Acceptance |
| --- | --- | --- | --- |
| rook_request_input | form capability | session, ref | Fill one current input and report `filled`. Read a new snapshot for the next ref. |
| rook_open_user_flow | URL capability and trusted launch setting | empty object | Report `accepted_external`. The host application must verify completion independently. |

An explicit empty elicitation object enables form mode for compatibility.
The 22 existing tools remain available without elicitation. A page cannot initiate
prompts. A broker-fetched top-level HTTPS session may offer native HTML inputs
with a recognized `contact_field`. Owned loopback tests can opt into
`http://127.0.0.1:PORT`. Synthetic loads and iframe sessions are excluded.
The hint comes from HTML autocomplete and type. Labels are fixed. Disabled,
readonly, hidden and inert inputs are excluded or refused on use. CSS focusability,
DOM revision, session, origin and field type are checked before insertion.
A page may lie about the purpose of any field. Confirm the site independently.

### Registration

A client can handle the following exchange. Only the user supplies the value
in the client's own form. Each JSON object is one stdio line.

~~~json
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"rook_request_input","arguments":{"session":"SESSION","ref":"CURRENT_REF"}}}
{"jsonrpc":"2.0","id":"rook-input-1","method":"elicitation/create","params":{"mode":"form","message":"Share Email address with https://example.org? The page and agent can read it immediately. Never enter passwords, verification codes or tokens here.","requestedSchema":{"type":"object","properties":{"value":{"type":"string","title":"Email address","minLength":1,"maxLength":256}},"required":["value"]}}}
{"jsonrpc":"2.0","id":"rook-input-1","result":{"action":"accept","content":{"value":"guest@example.org"}}}
{"jsonrpc":"2.0","id":7,"result":{"content":[{"type":"text","text":"{\"status\":\"filled\"}"}],"isError":false}}
~~~

The client may respond with `{"action":"decline"}` or `{"action":"cancel"}`
as the result instead. Keep response frames out of model transcripts and logs.
The page receives input/change events and can transmit the value immediately.
The agent can subsequently read it using snapshot or evaluate. This mechanism
is only for non-secret contact data. No key stream is sent to the agent.
In the example, Enter confirms one value. An empty answer skips it. The example
does not click a submit button or synthesize an Enter key on the site. Require a
separate user decision before submitting. The example closes its temporary session.

~~~sh
python3 examples/interactive.py target/release/rook --page https://account.example.org/register --field given-name --field email
~~~

Replace the example origin with a site you trust. Repeated field names select
the first matching input. A host can use exact refs for more complex forms.
To try the full prompt sequence locally, use fictional details and run

```sh
python3 examples/interactive.py target/rook-stall-strict/release/rook --demo
```

The host starts a temporary registration form on a private loopback port.
It prompts for first name, email and organization, then closes the session and server.
Each demo prompt shows the field number and asks for fictional details.
On completion or cancellation, the terminal shows counts without values.
The demo never submits the form or creates an account. In the terminal, type
`/cancel` to stop the entire sequence, including at a browser approval prompt.

Add `--dialog` with a Python that includes Tk 8.6 to show each prompt in a local window.
Enter in the text box shares a nonempty field, Skip declines it, and Cancel, Escape or closing the
window cancels the request. The window closes automatically at expiration.
Opening a browser uses the window's Open browser button and displays the exact
configured URL.

### Passwords, verification codes and OAuth

Configure one canonical HTTPS entry point on the trusted server command line,
for example `rook mcp --user-flow-url https://account.example.org/connect`.
Use an application-owned login start page with no user-specific data or tokens.
No model or page URL argument is accepted. The client must compare the complete
URL with its trusted configuration before opening the system browser. The
application is responsible for its own consent, OAuth state, PKCE, callback
validation and authenticated completion. Rook does not receive credentials,
import browser cookies, redeem tokens or claim the session is logged in.
To exercise the client UI use the same flag with `examples/interactive.py`.
The macOS terminal client waits for one UTF-8 line per prompt. A blank line
skips the field. When the permission window expires it discards partial terminal
input and ends the session without waiting for Enter. The built-in terminal and
Tk hosts also discard pending input when Rook cancels the elicitation. Dialog hosts can supply
`ask_field` and `ask_open` callbacks. Both receive the prompt message, the
field title or exact configured URL, and an absolute monotonic deadline.
Returning `None` cancels the request. The client opens the configured URL only
after local approval and a matching, successful `accepted_external` response
within its 120 second window. The example prints `browser_opened` after the
system browser accepts the launch, or `open_failed` on launch failure. The
application still has to verify sign-in. The host accepts `filled` only for
an approved contact request and rejects unexpected result fields and status
values as `invalid_reply`. Only `filled` and `declined` advance registration
to the next prompt. A consent response cannot report `authorized`.
The desktop prompt shows time remaining until the host deadline. In a field,
press Return or keypad Enter to share a valid value, Skip to leave it unchanged,
or Escape to cancel. A browser prompt starts with focus outside the buttons
so a second Return from the previous field cannot approve a launch.
The Entra device host applies the earlier of the provider deadline and the local
consent deadline. It checks the deadline again after broker approval and before
opening the browser. A cancelled prompt closes without sending a late answer.

Hosts that use the Python reference helper can opt into early cancellation with
`responsive=True`. Their callbacks receive a keyword argument `revoked` to poll
while the prompt is open. With an `on_waiting` callback the helper also
requests and reports the MCP progress event before showing the form or URL.

In an app with OAuth, keep an application-owned transaction alive after the
browser opens. The app's OAuth library verifies the callback and redeems the
code for that transaction. Notify the agent only after the app verifies the
result, using a status such as authorized, declined or expired. Keep callback
parameters, tokens and authenticated browser cookies in the app that owns
the connection. Apply the same rule if the login is for registration or
account linking.

See [MCP elicitation](https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation),
[RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html) and
[RFC 9700](https://www.rfc-editor.org/rfc/rfc9700.html).


#### Microsoft Entra device authorization

`examples/entra_oauth.py` connects the same Rook URL consent to the Microsoft
Authentication Library (MSAL). Use a tenant and public application you own
with device authorization permitted and the delegated `User.Read` scope.
The reference host uses Tk 8.6 and was tested with MSAL 1.40.0 installed in
an isolated Python environment. [Microsoft Entra public client registration](https://learn.microsoft.com/en-us/entra/identity-platform/scenario-desktop-app-registration)

~~~sh
python3 examples/entra_oauth.py target/rook-stall-strict/release/rook --tenant-id "$TENANT_ID" --client-id "$CLIENT_ID"
~~~

After consent, the host opens the Microsoft verification page and keeps the
pairing code in a local desktop window. Code values and tokens stay outside
MCP and stdout. The first status is `browser_opened`. The final
`authorized` status requires a completed MSAL exchange for the current
window and a nonempty bearer token with a positive remaining lifetime.
The pairing window shows the remaining time. Closing it prevents a delayed
callback from starting a new exchange. A window response alone cannot
authorize the flow or pass through provider text. The device example checks
issuance only. Use the authorization code example below for a live Graph
permission check. Rejection, expiration, local cancellation and provider errors have
different outcomes. This example uses an in-memory cache for one connection;
the host app owns any credentials and storage it needs beyond this run.
[Microsoft Entra device authorization](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code)

#### Desktop authorization code and a verified callback

Register `examples/oauth/entra_authorization_code.py` as a separate local MCP
server alongside Rook. Configure the tenant and client IDs on the trusted host for a public
desktop application you own, with redirect URI `http://localhost` and delegated
`User.Read`. The example uses Python with Tk 8.6, MSAL 1.40.0 and the MCP Python
SDK 1.30.0 in a dedicated environment. [Microsoft desktop app registration](https://learn.microsoft.com/en-us/entra/identity-platform/scenario-desktop-app-registration)

~~~json
{
  "mcpServers": {
    "rook-entra": {
      "command": "/path/to/oauth-env/bin/python",
      "args": [
        "/path/to/Rook/examples/oauth/entra_authorization_code.py",
        "--tenant-id", "YOUR_TENANT_UUID",
        "--client-id", "YOUR_DESKTOP_APP_UUID"
      ]
    }
  }
}
~~~

The local desktop confirms consent before the provider session starts. MSAL
uses the system browser and handles PKCE, state, the loopback callback and code
redemption. With an MCP progress token, the tool reports the local approval,
browser launch and Graph verification stages. The host requests the delegated
Microsoft Graph `User.Read` scope and confirms that the issued access token
can read the signed-in user's ID through `GET /v1.0/me?$select=id`.
`authorized` requires both a verified callback and a successful Graph response.
`connection_rejected` means Graph returned HTTP 401 or 403.
`verification_unavailable` indicates that the Graph check could not be completed.
Before contacting Graph, the host requires the MSAL browser launch event
and a bearer response with a positive lifetime. Both desktop examples
reject empty tokens, whitespace and control characters. The Graph request
uses a fixed HTTPS destination and refuses redirects.

| Tool | Result |
| --- | --- |
| `rook_connect_entra` | Request consent and verify access. Returns `already_connected` if the local credential worker is still active. |
| `rook_entra_status` | Recheck Graph with the existing local credential. Expiration or a Graph authorization refusal clears the local connection. A temporary Graph failure can be retried. |
| `rook_disconnect_entra` | Close the local connection and reap its credential worker. |

Each tool accepts an empty object. Callback values, tokens and the Graph
account ID stay in the isolated worker. A connection is scoped to one local
stdio MCP host and lasts until the access token expires, disconnect, or host
exit. A host restart starts a fresh connection. Disconnect clears Rook's
credential. The system browser remains signed in according to its own account
state. Applications that need reuse after restart own their credential cache
and provider sign-out policy. [MSAL interactive authorization](https://learn.microsoft.com/en-us/python/api/msal/msal.application.publicclientapplication) · [Microsoft Graph Get user endpoint](https://learn.microsoft.com/graph/api/user-get) · [MCP progress](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/progress)

Rook remains available during the separate authorization request. Cancellation
closes the local worker and its loopback listener. A second concurrent connection
request to the same host returns `busy`.
