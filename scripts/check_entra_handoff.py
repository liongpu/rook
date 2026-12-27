#!/usr/bin/env python3
"""Run the Rook desktop handoff through MSAL with a deterministic provider."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
from threading import Event
import time
from unittest.mock import Mock, patch

import msal
from requests import Response

sys.dont_write_bytecode = True
EXAMPLES = Path(__file__).resolve().parents[1] / 'examples'
sys.path.insert(0, str(EXAMPLES))
from entra_oauth import (ENTRA_AUTHORITY, McpClient, approve_mcp_browser, authorize, show_code)
from interaction_dialog import Dialogs

ENTRY = 'https://microsoft.com/devicelogin'
TENANT = '00000000-0000-4000-8000-000000000001'
CLIENT = '00000000-0000-4000-8000-000000000002'
PROVIDER = f'{ENTRA_AUTHORITY}/{TENANT}'
DEVICE = 'private-fixture-device-code'
PAIRING = 'FIXTURE01'
TOKEN = 'private-fixture-access-token'


class Provider:
    def __init__(self, token_responses, entry):
        self.responses = iter(token_responses)
        self.entry = entry
        self.requests = []
        self.poll_times = []

    def get(self, url, **_):
        assert url == f'{PROVIDER}/v2.0/.well-known/openid-configuration', url
        return self.reply({
            'issuer': f'{PROVIDER}/v2.0',
            'authorization_endpoint': f'{PROVIDER}/oauth2/v2.0/authorize',
            'token_endpoint': f'{PROVIDER}/oauth2/v2.0/token',
            'device_authorization_endpoint': f'{PROVIDER}/oauth2/v2.0/devicecode',
        })

    def post(self, url, *, data, **_):
        assert data['client_id'] == CLIENT
        self.requests.append(url)
        if url == f'{PROVIDER}/oauth2/v2.0/devicecode':
            assert 'User.Read' in data['scope'].split()
            assert 'offline_access' not in data['scope'].split()
            return self.reply({
                'verification_uri': self.entry, 'verification_uri_complete': 'https://ignored.example.org/link',
                'device_code': DEVICE, 'user_code': PAIRING, 'expires_in': 60, 'interval': 1,
                'message': 'provider display text is not used',
            })
        assert url == f'{PROVIDER}/oauth2/v2.0/token'
        assert data['grant_type'] == 'urn:ietf:params:oauth:grant-type:device_code'
        assert data['device_code'] == DEVICE
        self.poll_times.append(time.monotonic())
        payload = next(self.responses)
        return self.reply(payload, 400 if 'error' in payload else 200)

    @staticmethod
    def reply(payload, status=200):
        response = Response()
        response.status_code = status
        response.headers = {'Content-Type': 'application/json'}
        response._content = json.dumps(payload).encode('utf-8')
        return response


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    broker = args.rook.resolve(strict=True)
    inputs = [broker, broker.with_name('rook-worker'), Path(__file__), EXAMPLES / 'entra_oauth.py',
              EXAMPLES / 'interactive.py', EXAMPLES / 'interaction_dialog.py', EXAMPLES / 'entra_response.py',
              EXAMPLES.parent / 'scripts' / 'mcp_client.py']
    def pins():
        return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}

    before = pins()
    found = []

    def check(label, condition):
        if not condition:
            raise RuntimeError(label)
        found.append(label)

    def run(label, expected, provider_responses, *, approval=True, opened=True, entry=ENTRY):
        provider = Provider(provider_responses, entry)
        app = msal.PublicClientApplication(CLIENT, authority=PROVIDER, http_client=provider,
                                           exclude_scopes=['offline_access'], instance_discovery=False)
        ask = Mock(return_value=approval)
        rendered = Mock()
        statuses = []
        outbound_mcp = []
        send = McpClient.send
        def record_send(client, frame):
            outbound_mcp.append(frame)
            return send(client, frame)

        def await_provider(code, deadline, poll):
            rendered(code, deadline)
            return poll(lambda: False)

        with patch.object(McpClient, 'send', record_send), patch('webbrowser.open', return_value=opened) as launch:
            state = authorize(app, lambda url, deadline: approve_mcp_browser(
                broker, Mock(ask_open=ask), url, deadline), await_provider, statuses.append)
        check(label, state == expected)
        check(label + ' only sends the configured URL to the browser',
              launch.call_count == (1 if approval is True and entry == ENTRY else 0)
              and (not launch.called or launch.call_args.args == (ENTRY,)))
        wire = json.dumps(outbound_mcp)
        check(label + ' keeps provider codes and tokens outside MCP', all(
            item not in wire for item in (PAIRING, DEVICE, TOKEN, 'ignored.example.org')))
        if approval is True and opened and entry == ENTRY:
            check(label + ' reports browser opening before provider completion',
                  statuses == ['browser_opened'] and rendered.call_args.args[0] == PAIRING
                  and rendered.call_count == 1)
        else:
            check(label + ' stops before provider polling',
                  not provider.poll_times and not rendered.called and not statuses)
        return provider

    success = {'access_token': TOKEN, 'token_type': 'Bearer', 'expires_in': 3600, 'scope': 'User.Read'}
    provider = run('authorization confirmed', 'authorized', [
        {'error': 'authorization_pending'}, {'error': 'slow_down'}, success])
    dialogs = Mock()
    with patch('webbrowser.open') as launch:
        state = approve_mcp_browser(broker, dialogs, ENTRY, time.monotonic() - 1)
    check('expired device flow cannot prompt or launch the browser',
          state == 'expired' and not dialogs.ask_open.called and not launch.called)
    poll = provider.poll_times
    check('MSAL waits between requests and backs off on slow_down',
          len(poll) == 3 and poll[1] - poll[0] >= 1 and poll[2] - poll[1] >= 6)
    run('provider denies consent', 'declined', [{'error': 'authorization_declined'}])
    run('provider expires code', 'expired', [{'error': 'expired_token'}])
    run('unexpected token response', 'provider_error', [{'token_type': 'Bearer'}])
    run('user declines browser launch', 'declined', [], approval=False)
    run('user cancels browser launch', 'cancelled', [], approval=None)
    run('local browser launch fails', 'open_failed', [], opened=False)
    run('unexpected verification URL', 'provider_error', [], entry='https://fixture.example.org/verify')

    auth = Mock()
    auth.initiate_device_flow.return_value = {
        'verification_uri': ENTRY, 'user_code': PAIRING, 'device_code': DEVICE, 'expires_in': 60, 'interval': 1,
    }
    auth.acquire_token_by_device_flow.return_value = success
    for label, result in [('premature authorization', 'authorized'), ('unknown status', TOKEN)]:
        show, report = Mock(), Mock()
        outcome = authorize(auth, lambda *_: result, show, report=report)
        check(label + ' is rejected before polling', outcome == 'provider_error'
              and not show.called and not report.called and not auth.acquire_token_by_device_flow.called)
    cancelled = authorize(auth, lambda *_: 'accepted_external',
                          lambda code, deadline, poll: poll(lambda: True), report=lambda _: None)
    check('cancelled flow cannot start token exchange', cancelled == 'cancelled'
          and not auth.acquire_token_by_device_flow.called)
    with patch('entra_oauth.time.monotonic', side_effect=[0, 0, 60]):
        expired = authorize(auth, lambda *_: 'accepted_external',
                            lambda code, deadline, poll: poll(lambda: False), report=lambda _: None)
    check('expired flow cannot start token exchange', expired == 'expired'
          and not auth.acquire_token_by_device_flow.called)

    stop = Event()
    def late_success(*_, **__):
        stop.set()
        return success

    auth.acquire_token_by_device_flow.side_effect = late_success
    interrupted = authorize(auth, lambda *_: 'accepted_external',
                            lambda code, deadline, poll: poll(stop.is_set), report=lambda _: None)
    check('success arriving after cancellation is not reported', interrupted == 'cancelled'
          and auth.acquire_token_by_device_flow.call_count == 1)

    def exchange(reply, display=lambda _code, _end, poll: poll(lambda: False)):
        provider = Mock()
        provider.initiate_device_flow.return_value = auth.initiate_device_flow.return_value.copy()
        provider.acquire_token_by_device_flow.return_value = reply
        events = []
        state = authorize(provider, lambda *_: 'accepted_external', display, report=events.append)
        if events != ['browser_opened']:
            raise RuntimeError('Unexpected device flow progress')
        return state, provider.acquire_token_by_device_flow

    for label, answer in [('premature success', 'authorized'), ('provider text', TOKEN),
                          ('malformed answer', {'status': 'authorized'})]:
        state, request_token = exchange(success, lambda *_: answer)
        check('pairing window refuses ' + label, state == 'provider_error' and not request_token.called)

    def override(_code, _end, poll):
        poll(lambda: False)
        return 'authorized'

    state, request_token = exchange({'error': 'authorization_declined'}, override)
    check('window cannot turn a rejected exchange into success',
          state == 'provider_error' and request_token.call_count == 1)
    saved = []
    def dismiss(_code, _end, poll):
        saved.append(poll)
        return 'cancelled'
    state, request_token = exchange(success, dismiss)
    check('dismissed window cannot start a delayed exchange',
          state == saved[0](lambda: False) == 'cancelled' and not request_token.called)

    def repeated(_code, _end, poll):
        saved.append(poll(lambda: False))
        return poll(lambda: False)
    state, request_token = exchange(success, repeated)
    check('each device flow polls through MSAL at most once',
          saved[-1] == 'authorized' and state == 'cancelled' and request_token.call_count == 1)
    for label, payload in [
            ('empty token', dict(success, access_token=' ')),
            ('control in token', dict(success, access_token=TOKEN+'\r')),
            ('non-bearer type', dict(success, token_type='other')),
            ('expired token', dict(success, expires_in=0)),
            ('boolean lifetime', dict(success, expires_in=True)),
            ('missing metadata', {'access_token': TOKEN}),
            ('malformed result', None),
            ('malformed error', {'error': []})]:
        check('device flow rejects ' + label, exchange(payload)[0] == 'provider_error')
    check('decimal lifetime and case-insensitive bearer type',
          exchange(dict(success, token_type='bearer', expires_in='30'))[0] == 'authorized')
    with patch('entra_oauth.time.monotonic', side_effect=[0, 0, 1, 2, 4]):
        state, request_token = exchange(dict(success, expires_in=2))
    check('token expiry before the window returns wins over success',
          state == 'expired' and request_token.call_count == 1)

    dialogs = Dialogs()
    done = Event()
    from tkinter import ttk
    countdown_seen = []
    try:
        def cancel():
            window, = dialogs.root.winfo_children()
            frame, = window.winfo_children()
            entry, = [w for w in frame.winfo_children() if isinstance(w, ttk.Entry)]
            button, = [w for w in frame.winfo_children() if isinstance(w, ttk.Button)]
            countdown_seen.extend(window.getvar(str(w.cget('textvariable')))
                                  for w in frame.winfo_children()
                                  if isinstance(w, ttk.Label) and w.cget('textvariable'))
            if entry.get() == PAIRING:
                button.invoke()

        def wait(cancelled):
            while not cancelled():
                time.sleep(0.01)
            done.set()
            return 'cancelled'

        dialogs.root.after(150, cancel)
        shown = show_code(dialogs.root, PAIRING, time.monotonic() + 2, wait)
        check('local code window remains visible and can cancel provider wait',
              shown == 'cancelled' and done.wait(1) and not dialogs.root.winfo_children())
        check('countdown discloses no provider values', len(countdown_seen) == 1
              and countdown_seen[0].startswith('Waiting for Microsoft')
              and all(s not in countdown_seen[0] for s in (TOKEN, DEVICE, PAIRING)))
        shown = show_code(dialogs.root, PAIRING, time.monotonic() + 2, lambda _: 'authorized')
        check('local code window closes on confirmed authorization',
              shown == 'authorized' and not dialogs.root.winfo_children())
    finally:
        dialogs.close()

    check('source and retained pair unchanged', before == pins())
    result = {'provider': 'Microsoft Entra device authorization', 'msal_version': msal.__version__,
              'scope': 'Real desktop widgets, strict Rook stdio, and real MSAL with a simulated provider HTTP transport.',
              'passed': len(found), 'checks': found, 'pins': before}
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    print(len(found), 'checks passed')


if __name__ == '__main__':
    main()
