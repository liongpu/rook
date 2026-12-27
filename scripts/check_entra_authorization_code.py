#!/usr/bin/env python3
"""Exercise the trusted Entra MCP tool with real SDKs and an isolated provider fixture."""
import argparse
import base64
from contextlib import redirect_stdout
import hashlib
import io
from importlib.metadata import version
import json
import os
from pathlib import Path
import queue
import socket
import sys
from tempfile import TemporaryDirectory
from threading import Thread
import time
from urllib.error import HTTPError
from urllib.parse import parse_qs, urlencode, urlsplit
from urllib.request import ProxyHandler, Request, build_opener
from unittest.mock import patch

from mcp_client import McpClient
import msal
from requests import Response, Timeout

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = ROOT/'examples/oauth/entra_authorization_code.py'
sys.path.insert(0, str(EXAMPLE.parent))
from entra_authorization_code import (ENTRA_AUTHORITY, GRAPH_ME, GRAPH_SCOPE, MAX_GRAPH_RESPONSE,
                                      authorize, make_server, run_worker, serve_connection, verify_connection)
sys.dont_write_bytecode = True

TENANT = '00000000-0000-4000-8000-000000000001'
CLIENT = '00000000-0000-4000-8000-000000000002'
AUTHORITY = f'{ENTRA_AUTHORITY}/{TENANT}'
CODE = 'private-fixture-oauth-code'
TOKEN = 'private-fixture-access-token'
PROFILE_ID = '00000000-0000-4000-8000-000000000003'


def process_exists(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


def wait_for_exit(pid):
    deadline = time.monotonic() + 2
    while time.monotonic() < deadline and process_exists(pid):
        time.sleep(0.02)
    return not process_exists(pid)


class Provider:
    def __init__(self, expires_in=3600):
        self.calls = []
        self.authorization = {}
        self.expires_in = expires_in

    def get(self, url, **_):
        assert url == f'{AUTHORITY}/v2.0/.well-known/openid-configuration'
        return self.reply({'issuer': f'{AUTHORITY}/v2.0',
                           'authorization_endpoint': f'{AUTHORITY}/oauth2/v2.0/authorize',
                           'token_endpoint': f'{AUTHORITY}/oauth2/v2.0/token'})

    def post(self, url, *, data, **_):
        assert url == f'{AUTHORITY}/oauth2/v2.0/token'
        self.calls.append(dict(data))
        assert data['grant_type'] == 'authorization_code' and data['code'] == CODE
        assert data['client_id'] == CLIENT and 'client_secret' not in data
        assert data['redirect_uri'] == self.authorization['redirect_uri']
        challenge = base64.urlsafe_b64encode(hashlib.sha256(data['code_verifier'].encode('ascii')).digest())
        assert challenge.decode('ascii').rstrip('=') == self.authorization['code_challenge']
        return self.reply({'access_token': TOKEN, 'scope': 'User.Read', 'token_type': 'Bearer',
                           'expires_in': self.expires_in})

    @staticmethod
    def reply(payload):
        response = Response()
        response.status_code = 200
        response.headers = {'Content-Type': 'application/json'}
        response._content = json.dumps(payload).encode('utf-8')
        response._content_consumed = True
        return response


def fixture(outcome, emit, *, on_listen=None, on_connection=None, on_status=None):
    provider = Provider(expires_in=1 if outcome == 'idle_expiry' else 3600)
    app = msal.PublicClientApplication(CLIENT, authority=AUTHORITY, instance_discovery=False,
                                       http_client=provider, exclude_scopes=['offline_access'])
    callbacks = queue.SimpleQueue()
    threads = []
    graph_calls = []

    def graph_get(url, *, headers, timeout, allow_redirects, stream):
        assert url == GRAPH_ME and headers == {'Authorization': f'Bearer {TOKEN}', 'Accept': 'application/json'}
        assert timeout == 5 and not allow_redirects and stream and len(provider.calls) == 1
        graph_calls.append(url)
        if outcome == 'verification_pending':
            time.sleep(20)
        if outcome == 'status_pending' and len(graph_calls) > 1:
            on_status()
            time.sleep(20)
        response = Provider.reply({'id': PROFILE_ID})
        if outcome == 'connection_rejected' or (outcome == 'status_rejected' and len(graph_calls) > 1):
            response.status_code = 403
        if outcome == 'status_unavailable' and len(graph_calls) == 2:
            response.status_code = 503
        return response

    def send_callback(redirect, data):
        request = Request(redirect, data=urlencode(data).encode(), method='POST')
        return build_opener(ProxyHandler({})).open(request, timeout=4)

    def callback(redirect, state):
        try:
            if outcome == 'mismatch_then_accept':
                try:
                    send_callback(redirect, {'state': 'unrelated-fixture-state', 'code': CODE})
                except HTTPError as error:
                    assert error.code == 400 and not provider.calls
                    callbacks.put('state_rejected')
                    error.close()
                else:
                    raise AssertionError('Callback accepted a different state')
            data = {'error': 'access_denied'} if outcome == 'declined' else {'code': CODE}
            with send_callback(redirect, {'state': state, **data}) as page:
                body = page.read()
                assert CODE.encode() not in body and TOKEN.encode() not in body
            callbacks.put('completed')
        except Exception as error:
            callbacks.put(error)

    def open_browser(uri):
        target = urlsplit(uri)
        assert target.scheme == 'https' and target.netloc == 'login.microsoftonline.com'
        assert target.path == f'/{TENANT}/oauth2/v2.0/authorize'
        params = {name: values[0] for name, values in parse_qs(target.query).items()}
        provider.authorization = params
        redirect = urlsplit(params['redirect_uri'])
        assert redirect.scheme == 'http' and redirect.hostname == 'localhost' and redirect.port
        assert params['response_mode'] == 'form_post' and params['code_challenge_method'] == 'S256'
        assert params['state'] and params['code_challenge'] and 'code_verifier' not in params
        assert GRAPH_SCOPE in params['scope'].split()
        if on_listen:
            on_listen(redirect.port)
        if outcome not in ('expired', 'pending'):
            t = Thread(target=callback, args=(params['redirect_uri'], params['state']), daemon=True)
            threads.append(t)
            t.start()
        return True

    with (
        patch('webbrowser.open', side_effect=open_browser),
        patch('entra_authorization_code.requests.get', side_effect=graph_get),
    ):
        status, connection = authorize(app, emit, timeout={'expired': 1, 'pending': 20}.get(outcome, 8))
        assert (connection is not None) == (status == 'authorized')
        if connection is not None and on_connection is not None:
            on_connection(connection)
    for t in threads:
        t.join(4)
        assert not t.is_alive()
    observed = []
    while not callbacks.empty():
        event = callbacks.get_nowait()
        if isinstance(event, Exception):
            raise event
        observed.append(event)
    return status, len(provider.calls), len(graph_calls), observed


def child_program(mode, gate, pidfile):
    pidfile.write_text(str(os.getpid()))
    print('waiting_for_approval', flush=True)
    start = time.monotonic()
    while not gate.exists() and time.monotonic() - start < 20:
        time.sleep(0.02)
    if not gate.exists():
        return
    def emit(message):
        print(message, flush=True)

    def retain(connection):
        emit('authorized')
        serve_connection(connection, emit)

    if mode in ('approved', 'connection_rejected', 'verification_pending', 'idle_expiry',
                'status_rejected', 'status_unavailable', 'status_pending'):
        result, calls, graph_calls, events = fixture(
            mode, emit, on_connection=retain, on_status=pidfile.with_suffix('.status').touch,
        )
        assert calls == 1 and graph_calls >= 1 and events == ['completed']
        if result == 'authorized':
            return
    elif mode == 'pending':
        result, calls, graph_calls, _ = fixture(
            'pending', lambda message: print(message, flush=True),
            on_listen=lambda port: pidfile.with_suffix('.port').write_text(str(port)),
        )
        assert not calls and not graph_calls
    elif mode == 'unverified_success':
        print('browser_launch_requested', flush=True)
        result = 'authorized'
    else:
        # Invalid child protocol fixture. Verify the MCP host discards the line
        # and never forwards its raw contents.
        result = 'private-fixture-unrecognized-worker-output'
    print(result, flush=True)


def fixture_server(mode, gate, pidfile):
    args = [sys.executable, '-B', str(Path(__file__).resolve()), '--worker-fixture', mode, str(gate), str(pidfile)]
    make_server(args).run(transport='stdio')


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args(argv)
    broker = args.rook.resolve(strict=True)
    paths = [EXAMPLE, EXAMPLE.parent.parent/'interaction_dialog.py', Path(__file__),
             EXAMPLE.parent.parent/'entra_response.py',
             ROOT/'scripts/mcp_client.py', broker, broker.with_name('rook-worker')]

    def pins():
        return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}

    before = pins()
    checks = []

    def check(label, condition):
        if not condition:
            raise RuntimeError(label)
        checks.append(label)

    for fixture_case, expected, count, receipts in (
        ('approved','authorized',1,['completed']),
        ('mismatch_then_accept','authorized',1,['state_rejected','completed']),
        ('connection_rejected','connection_rejected',1,['completed']),
        ('declined','declined',0,['completed']),
        ('expired','expired',0,[]),
    ):
        notices = []
        result, calls, graph_calls, observed = fixture(fixture_case, notices.append)
        expected_notices = ['browser_launch_requested'] + ['verifying_connection'] * count
        check(f'MSAL callback {fixture_case}', result == expected and calls == count
              and graph_calls == count and observed == receipts and notices == expected_notices)

    valid = {'access_token': TOKEN, 'token_type': 'Bearer', 'expires_in': 3600}
    for label, launched, response in (
        ('missing browser callback', False, valid),
        ('malformed result', True, None),
        ('blank token', True, dict(valid, access_token='  ')),
        ('control character', True, dict(valid, access_token=TOKEN+'\n')),
        ('embedded whitespace', True, dict(valid, access_token='a b')),
        ('malformed bearer type', True, dict(valid, token_type='Basic')),
        ('nonpositive lifetime', True, dict(valid, expires_in='0')),
        ('boolean lifetime', True, dict(valid, expires_in=True)),
        ('oversize lifetime', True, dict(valid, expires_in=10**1000)),
        ('mixed success and error', True, dict(valid, error='invalid_request')),
    ):
        notices = []

        def exchange(**kwargs):
            if launched:
                kwargs['on_before_launching_ui']('browser')
            return response

        with patch('entra_authorization_code.EntraApp') as client, \
                patch('entra_authorization_code.verify_connection', return_value='authorized') as graph:
            client.acquire_token_interactive.side_effect = exchange
            result = authorize(client, notices.append)
            check(label + ' cannot reach Graph', result == ('provider_error', None)
                  and not graph.called and notices == (['browser_launch_requested'] if launched else []))

    for label, http_status, mime, body, expected in (
        ('authentication refused', 401, 'application/json', b'{}', 'connection_rejected'),
        ('redirect', 302, 'application/json', b'{}', 'verification_unavailable'),
        ('rate limited', 429, 'application/json', b'{}', 'verification_unavailable'),
        ('unexpected representation', 200, 'text/html', b'<html>', 'verification_unavailable'),
        ('invalid object id', 200, 'application/json', b'{"id":"not-an-account-id"}', 'verification_unavailable'),
        ('malformed document', 200, 'application/json', b'{', 'verification_unavailable'),
        ('oversize response', 200, 'application/json', b' ' * (MAX_GRAPH_RESPONSE + 1), 'verification_unavailable'),
    ):
        response = Provider.reply({})
        response.status_code = http_status
        response.headers['Content-Type'] = mime
        response.headers['Location'] = 'https://other-process.invalid/'
        response._content = body
        with patch('entra_authorization_code.requests.get', return_value=response) as http:
            check(f'Graph {label}', verify_connection(TOKEN) == expected and http.call_count == 1
                  and http.call_args.args == (GRAPH_ME,) and not http.call_args.kwargs['allow_redirects'])
    with patch('entra_authorization_code.requests.get', side_effect=Timeout(TOKEN)):
        check('Graph timeout returns only a safe status', verify_connection(TOKEN) == 'verification_unavailable')

    output = io.StringIO()
    with patch('entra_authorization_code.approve', return_value='declined'), \
            patch('entra_authorization_code.EntraApp') as app, \
            patch('entra_authorization_code.logging.disable'), redirect_stdout(output):
        run_worker(TENANT,CLIENT)
    check('Local decline never creates a provider session',
          not app.called and output.getvalue().splitlines() == ['waiting_for_approval','declined'])

    with TemporaryDirectory(prefix='rook-entra-code-check-') as directory:
        temp=Path(directory)
        gate, pidfile = temp/'approved', temp/'worker-pid'
        def start(mode):
            client = McpClient([sys.executable,'-B',str(Path(__file__).resolve()),'--fixture-server',
                                mode,str(gate),str(pidfile)])
            return client

        client = start('approved')
        rook_client = McpClient([str(broker),'mcp'])
        received = []
        def take(client):
            frame = client.responses.get(timeout=15)
            if isinstance(frame, Exception):
                raise frame
            event, raw = frame
            received.append(raw.decode())
            return event

        def send_tool(client, key):
            client.send({'jsonrpc':'2.0','id':key,'method':'tools/call',
                         'params':{'name':'rook_connect_entra','arguments':{},'_meta':{'progressToken':key}}})

        def result_of(event):
            return event['result']['structuredContent']['status']

        def take_id(client, key):
            while True:
                event = take(client)
                if event.get('id') == key:
                    return event

        try:
            hello = client.initialize()
            check('Agent can discover fixed-scope connection lifecycle tools',
                  [tool['name'] for tool in hello['tools']] ==
                  ['rook_connect_entra', 'rook_entra_status', 'rook_disconnect_entra']
                  and all(not tool['inputSchema'].get('properties') for tool in hello['tools']))
            check('An unopened host starts disconnected',
                  json.loads(client.tool('rook_entra_status'))['status'] == 'not_connected')
            send_tool(client, 10)
            event = take(client)
            check('Approval stage streams before consent', event['method']=='notifications/progress'
                  and event['params']['progressToken']==10 and event['params']['progress']==1)
            rook_client.initialize()
            session = json.loads(rook_client.tool('rook_session_create'))['session']
            rook_client.tool('rook_load', {'session':session,'html':'<p id=status>Rook stays available</p>'})
            result = json.loads(rook_client.tool('rook_extract', {'session':session,'selector':'#status'}))
            check('Real Rook remains usable while the separate authorization waits for consent',
                  json.loads(result['page']['result']) == ['Rook stays available'])
            rook_client.tool('rook_session_close', {'session':session})
            client.send({'jsonrpc':'2.0','id':11,'method':'ping'})
            check('MCP stays responsive during consent', take_id(client,11)['result']=={})
            send_tool(client,12)
            check('One approval per host at a time', result_of(take_id(client,12))=='busy')
            gate.touch()
            event = take(client)
            check('Browser stage streams before completion',
                  event['method']=='notifications/progress' and event['params']['progress']==2)
            event = take(client)
            check('Connection verification streams after callback',
                  event['method']=='notifications/progress' and event['params']['progress']==3
                  and event['params']['total']==3)
            check('Verified callback reaches the agent as a safe result', result_of(take_id(client,10))=='authorized')
            check('The same connection serves another Graph operation',
                  json.loads(client.tool('rook_entra_status')) == {'status': 'authorized'})
            check('An existing connection skips another sign-in prompt',
                  json.loads(client.tool('rook_connect_entra'))['status'] == 'already_connected')
            independent = start('approved')
            try:
                independent.initialize()
                check('Another stdio host cannot observe the existing connection',
                      json.loads(independent.tool('rook_entra_status')) == {'status': 'not_connected'})
            finally:
                independent.close()
            check('Secrets and provider URLs never appear on MCP output',
                  all(item not in ''.join(received) for item in
                      (CODE,TOKEN,PROFILE_ID,'code_verifier','code_challenge','oauth2/v2.0/authorize')))
            first_worker = int(pidfile.read_text())
            check('Explicit disconnect ends the local connection',
                  json.loads(client.tool('rook_disconnect_entra'))['status'] == 'disconnected'
                  and json.loads(client.tool('rook_entra_status'))['status'] == 'not_connected')
            check('Disconnect reaps the credential worker before reporting success',
                  not process_exists(first_worker))
            check('Disconnect on an empty host is idempotent',
                  json.loads(client.tool('rook_disconnect_entra'))['status'] == 'not_connected')
        finally:
            rook_client.close()
            client.close()

        gate.unlink()
        pidfile.unlink()
        client = start('approved')
        try:
            client.initialize()
            send_tool(client,20)
            assert take(client)['params']['progress']==1
            worker = int(pidfile.read_text())
            client.send({'jsonrpc':'2.0','method':'notifications/cancelled','params':{'requestId':20}})
            for _ in range(100):
                try:
                    os.kill(worker,0)
                except ProcessLookupError:
                    break
                time.sleep(.02)
            else:
                raise AssertionError('Cancelled provider worker was not reaped')
            check('MCP cancellation reaps the local consent worker',True)
            send_tool(client,21)
            event = take(client)
            if event.get('id') == 20:
                check('Cancelled operation cannot report authorization',
                      event.get('result', {}).get('structuredContent', {}).get('status') != 'authorized')
                event = take(client)
            check('Cancellation releases the host for a new request',
                  event.get('params', {}).get('progressToken')==21)
            client.send({'jsonrpc':'2.0','method':'notifications/cancelled','params':{'requestId':21}})
        finally:
            client.close()

        client = start('pending')
        gate.touch()
        try:
            client.initialize()
            send_tool(client,40)
            assert take(client)['params']['progress']==1
            assert take(client)['params']['progress']==2
            portfile = pidfile.with_suffix('.port')
            for _ in range(100):
                if portfile.exists() and portfile.stat().st_size:
                    break
                time.sleep(.02)
            port=int(portfile.read_text())
            with socket.create_connection(('127.0.0.1',port),timeout=2):
                pass
            client.send({'jsonrpc':'2.0','method':'notifications/cancelled','params':{'requestId':40}})
            for _ in range(100):
                try:
                    with socket.create_connection(('127.0.0.1',port),timeout=.05):
                        pass
                except ConnectionRefusedError:
                    check('Cancelling during callback wait closes the SDK loopback listener',True)
                    break
                except TimeoutError:
                    pass
                time.sleep(.02)
            else:
                raise AssertionError('Cancelled callback listener remained open')
        finally:
            client.close()

        gate.touch()
        for mode, expected, label in (
            ('invalid', 'unavailable', 'Malformed worker output is replaced with a safe failure'),
            ('unverified_success', 'unavailable', 'Success without the verification stage is discarded'),
            ('connection_rejected', 'connection_rejected', 'Graph rejection reaches the agent as status only'),
        ):
            client = start(mode)
            received.clear()
            try:
                client.initialize()
                send_tool(client,30)
                check(label, result_of(take_id(client,30)) == expected
                      and not any('private-fixture-unrecognized-worker' in raw for raw in received)
                      and not any(PROFILE_ID in raw or TOKEN in raw for raw in received))
            finally:
                client.close()

        client = start('verification_pending')
        try:
            client.initialize()
            send_tool(client,50)
            for step in (1, 2, 3):
                assert take(client)['params']['progress']==step
            worker = int(pidfile.read_text())
            client.send({'jsonrpc':'2.0','method':'notifications/cancelled','params':{'requestId':50}})
            for _ in range(100):
                try:
                    os.kill(worker,0)
                except ProcessLookupError:
                    break
                time.sleep(.02)
            else:
                raise AssertionError('Cancelled Graph verification worker was not reaped')
            check('Cancellation reaps the worker during Graph verification', True)
        finally:
            client.close()

        for mode, expected, label in (
            ('status_rejected', 'connection_rejected', 'A later Graph refusal clears the local connection'),
            ('idle_expiry', 'expired', 'The isolated worker expires while idle'),
        ):
            client = start(mode)
            try:
                client.initialize()
                check(f'{mode} starts authorized',
                      json.loads(client.tool('rook_connect_entra'))['status'] == 'authorized')
                worker = int(pidfile.read_text())
                if mode == 'idle_expiry':
                    check('An idle connection is reaped before the next agent call', wait_for_exit(worker))
                check(label, json.loads(client.tool('rook_entra_status'))['status'] == expected
                      and json.loads(client.tool('rook_entra_status'))['status'] == 'not_connected')
                check(f'{mode} leaves no credential worker', not process_exists(worker))
            finally:
                client.close()

        client = start('status_unavailable')
        try:
            client.initialize()
            assert json.loads(client.tool('rook_connect_entra'))['status'] == 'authorized'
            worker = int(pidfile.read_text())
            check('A transient status failure can be retried without another browser sign-in',
                  json.loads(client.tool('rook_entra_status')) == {'status': 'verification_unavailable'}
                  and json.loads(client.tool('rook_entra_status')) == {'status': 'authorized'})
        finally:
            client.close()
        check('Server shutdown reaps its connected worker', not process_exists(worker))

        client = start('status_pending')
        try:
            client.initialize()
            assert json.loads(client.tool('rook_connect_entra')) == {'status': 'authorized'}
            worker = int(pidfile.read_text())
            client.send({'jsonrpc':'2.0','id':60,'method':'tools/call',
                         'params':{'name':'rook_entra_status','arguments':{}}})
            marker = pidfile.with_suffix('.status')
            deadline = time.monotonic() + 2
            while not marker.exists() and time.monotonic() < deadline:
                time.sleep(.02)
            assert marker.exists()
            check('Disconnect reports busy during the current status operation',
                  json.loads(client.tool('rook_disconnect_entra')) == {'status': 'busy'})
            client.send({'jsonrpc':'2.0','method':'notifications/cancelled','params':{'requestId':60}})
            check('Cancelled status reports the MCP cancellation error',
                  'error' in take_id(client,60))
            check('Cancelling a status check reaps its credential worker', wait_for_exit(worker))
            check('A cancelled status check clears the connection',
                  json.loads(client.tool('rook_entra_status')) == {'status': 'not_connected'})
        finally:
            client.close()

        client = start('approved')
        try:
            client.initialize()
            assert json.loads(client.tool('rook_connect_entra')) == {'status': 'authorized'}
            worker = int(pidfile.read_text())
        finally:
            client.abort()
        check('Loss of the owning server closes its idle credential worker', wait_for_exit(worker))

    check('Rook executable fingerprints unchanged', pins()==before)
    args.output.write_text(json.dumps({
        'scope':'Real MSAL authorization code and MCP stdio SDKs with a browser and provider fixture, including the Graph contract. No live tenant sign-in.',
        'msal_version':msal.__version__,'mcp_version':version('mcp'),
        'checks':checks,'passed':len(checks),'pins':before,
    },indent=2)+'\n')
    print(f'{len(checks)} Entra authorization code checks passed')


if __name__ == '__main__':
    if sys.argv[1:2] in (['--fixture-server'], ['--worker-fixture']):
        action, mode, gate, pidfile = sys.argv[1:]
        (fixture_server if action == '--fixture-server' else child_program)(mode, Path(gate),Path(pidfile))
    else:
        main(sys.argv[1:])
