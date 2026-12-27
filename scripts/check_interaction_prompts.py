#!/usr/bin/env python3
"""Exercise bidirectional MCP frames with a private, ephemeral registration fixture."""
import argparse
from contextlib import redirect_stdout
import io
import runpy
from unittest.mock import Mock, patch
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import time
import threading
import subprocess
import sys

from mcp_client import McpClient

ENTRY = 'https://account.example.org/connect'
FIELDS = ('name', 'given-name', 'family-name', 'email', 'organization', 'tel')
FORM = 'rook_request_input'
URL = 'rook_open_user_flow'
CANARY = 'visitor@example.org'
HTML = ('''<!doctype html><form onsubmit="event.preventDefault();document.title='submitted'">'''
        + ''.join(f'<input id="{key}" autocomplete="{key}" type="{key if key in ("email", "tel") else "text"}" placeholder="untrusted">' for key in FIELDS)
        + '''<input id="password" type="password" autocomplete="email">
        <input id="otp" autocomplete="one-time-code"><input id="login" autocomplete="username">
        <input id="disabled" disabled autocomplete="email"><input id="readonly" readonly autocomplete="name">
        <input id="hidden" style="display:none" autocomplete="name"><button>Send</button></form>''')


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        body = HTML.encode()
        self.send_response(200)
        self.send_header('Content-Type', 'text/html')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def initialize(client, capabilities):
    client.call('initialize', {'protocolVersion': '2025-11-25', 'capabilities': capabilities,
                               'clientInfo': {'name': 'Rook consent check', 'version': '1'}})
    client.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
    return {t['name'] for t in client.call('tools/list')['result']['tools']}


def terminal_checks(check):
    terminal = runpy.run_path(str(Path(__file__).resolve().parents[1]/'examples/interactive.py'))
    request = terminal['request']
    interact = terminal['interact']
    import os
    reader, writer = os.pipe()
    with os.fdopen(reader, 'r') as stream, os.fdopen(writer, 'wb', buffering=0) as pipe, \
            patch.object(sys, 'stdin', stream), redirect_stdout(io.StringIO()):
        pipe.write('Hà\r\n\nunfinished'.encode())
        read = terminal['read_answer']
        check('pipe UTF-8 and CRLF', read('', time.monotonic()+1) == 'Hà')
        check('pipe next blank line', read('', time.monotonic()+1) == '')
        check('partial line expires without Enter', read('', time.monotonic()+0.1) is None)
        pipe.write(b'x' * 1025)
        try:
            read('', time.monotonic()+2)
        except ValueError:
            check('oversize terminal line stops session', True)
        else:
            raise AssertionError('Unbounded prompt')

    for label, name, times, state, launch, expected in [
        ('approved browser', URL, [0, 1, 2], 'accepted_external', True, 'accepted_external'),
        ('browser failure', URL, [0, 1, 2], 'accepted_external', False, 'open_failed'),
        ('expired at server', URL, [0, 1], 'expired', None, 'expired'),
        ('expired before launch', URL, [0, 1, 120], 'accepted_external', None, 'expired'),
        ('late browser approval', URL, [0, 121], 'expired', None, 'expired'),
        ('late contact', FORM, [0, 121], 'expired', None, 'expired'),
        ('closed local dialog', URL, [0, 1], 'cancelled', None, 'cancelled'),
    ]:
        client = Mock(seq=0)
        params = {'message': 'contact', 'mode': 'url' if name == URL else 'form', 'url': ENTRY,
                  'requestedSchema': {'properties': {'value': {'title': 'email'}}}}
        prompt = {'jsonrpc': '2.0', 'id': 'p', 'method': 'elicitation/create', 'params': params}
        reply = {'jsonrpc': '2.0', 'id': 1, 'result': {'content': [{'text': json.dumps({'status': state})}]}}
        client.responses.get.side_effect = [(prompt, 0), (reply, 0)]
        with redirect_stdout(io.StringIO()), \
                patch('time.monotonic', side_effect=times), patch('webbrowser.open', return_value=launch) as opened:
            outcome = request(client, name, {}, ENTRY,
                              ask_open=lambda *_: None if state == 'cancelled' else True,
                              ask_field=lambda *_: CANARY)
        if launch is None:
            opened.assert_not_called()
        else:
            opened.assert_called_once_with(ENTRY, new=2)
        action = 'cancel' if times[1] >= 120 or state == 'cancelled' else 'accept'
        check(label, outcome == expected and client.send.call_args.args[0]['result'] == {'action': action})

    client = Mock(seq=0)
    with patch('time.monotonic', return_value=5):
        check('expired provider skips consent', request(client, URL, {}, ENTRY, provider_deadline=5)
              == 'expired' and not client.send.called)
    ask = Mock(return_value=True)
    client.responses.get.side_effect = [
        ({'jsonrpc': '2.0', 'method': 'elicitation/create', 'id': 'provider',
          'params': {'mode': 'url', 'url': ENTRY, 'message': 'Connect'}}, 0),
        ({'jsonrpc': '2.0', 'id': 1, 'result': {'content': [{'text': '{"status":"accepted_external"}'}]}}, 0),
    ]
    with patch('time.monotonic', side_effect=[0, 4, 5]), patch('webbrowser.open') as opened:
        state = request(client, URL, {}, ENTRY, ask_open=ask, provider_deadline=5)
    check('provider expires during broker reply', state == 'expired' and not opened.called
          and ask.call_args.args == ('Connect', ENTRY, 5))

    def host_client(version='2025-11-25', **kwargs):
        client = Mock(**kwargs)
        client.call.return_value = {'result': {'protocolVersion': version}}
        return client

    for flow in [ENTRY, None]:
        client = host_client('2024-11-05')
        out = io.StringIO()
        with redirect_stdout(out), patch('webbrowser.open') as opened:
            interact(client, argparse.Namespace(user_flow_url=flow), {})
        check('protocol mismatch stops ' + ('browser' if flow else 'form'),
              out.getvalue() == 'unavailable\n' and not opened.called and not client.tool.called
              and not client.send.called and client.close.called)

    client = host_client()
    client.tool.side_effect = [json.dumps({'session': 'fixture'}), json.dumps({'page': {'snapshot': {
        'nodes': [{'contact_field': 'given-name', 'ref': 'one'}, {'contact_field': 'email', 'ref': 'two'}],
    }}}), '{}']
    submit = Mock(return_value='field_unavailable')
    with patch.dict(interact.__globals__, request=submit), redirect_stdout(io.StringIO()):
        interact(client, argparse.Namespace(user_flow_url=None, demo=False, page=ENTRY, field=['given-name', 'email']), {})
    check('revoked field stops the registration sequence', submit.call_count == 1)

    check('revoked field closes the session before transport teardown',
          client.tool.call_args.args == ('rook_session_close', {'session': 'fixture'})
          and client.close.call_count == 1)

    status = terminal['prompt_status']
    for label, name, action, reply, failed in [
        ('provider state in browser consent', URL, 'accept', {'status': 'authorized'}, False),
        ('untrusted status text', URL, 'accept', {'status': CANARY}, False),
        ('unexpected result fields', FORM, 'accept', {'status': 'filled', 'value': CANARY}, False),
        ('fill after Skip', FORM, 'decline', {'status': 'filled'}, False),
        ('fill after cancellation', FORM, 'cancel', {'status': 'filled'}, False),
        ('failure marked filled', FORM, 'accept', {'status': 'filled'}, True),
        ('field reply on browser request', URL, 'accept', {'status': 'filled'}, False),
        ('browser reply on field request', FORM, 'accept', {'status': 'accepted_external'}, False),
        ('browser approval without prompt', URL, None, {'status': 'accepted_external'}, False),
    ]:
        result = {'content': [{'type': 'text', 'text': json.dumps(reply)}], 'isError': failed}
        check(label, status(result, name, action) == 'invalid_reply')

    for state in ('authorized', 'accepted_external', CANARY):
        client = host_client(seq=0)
        client.responses.get.return_value = ({'jsonrpc': '2.0', 'id': 1, 'result': {
            'content': [{'type': 'text', 'text': json.dumps({'status': state})}]}}, 0)
        out = io.StringIO()
        with redirect_stdout(out), patch('webbrowser.open') as opened:
            interact(client, argparse.Namespace(user_flow_url=ENTRY), {})
        check('unexpected browser result is redacted ' + str(len(state)),
              out.getvalue() == 'invalid_reply\n' and not opened.called)

    client = host_client()
    out = io.StringIO()
    with patch.dict(interact.__globals__, request=Mock(return_value='accepted_external')), redirect_stdout(out):
        interact(client, argparse.Namespace(user_flow_url=ENTRY), {})
    check('browser launch is distinct from authorization', out.getvalue() == 'browser_opened\n')


def dialog_checks(check, client, session, page, origin):
    examples = Path(__file__).resolve().parents[1] / 'examples'
    sys.path.insert(0, str(examples))
    from interaction_dialog import Dialogs
    from tkinter import ttk
    request = runpy.run_path(str(examples / 'interactive.py'))['request']
    dialogs = Dialogs()
    observed = []

    def interact(action, field='', text=''):
        window, = dialogs.root.winfo_children()
        frame, = window.winfo_children()
        if field:
            entry, = [widget for widget in frame.winfo_children() if isinstance(widget, ttk.Entry)]
            entry.insert(0, text)
        buttons, = [widget for widget in frame.winfo_children() if isinstance(widget, ttk.Frame)]
        if action == 'repeat-return':
            initial = window.focus_lastfor()
            observed.append((initial == frame, [
                window.getvar(str(label.cget('textvariable'))) for label in frame.winfo_children()
                if isinstance(label, ttk.Label) and label.cget('textvariable')
            ]))
            initial.focus_force()
            initial.event_generate('<Return>', when='tail')
            initial.event_generate('<KP_Enter>', when='tail')
            # The user still has to explicitly decide after those keystrokes.
            dialogs.root.after(100, lambda: interact('Decline') if window.winfo_exists() else None)
        elif action in ('enter', 'keypad-enter'):
            entry.focus_force()
            entry.event_generate('<Return>' if action == 'enter' else '<KP_Enter>', when='tail')
        elif action == 'escape':
            entry.focus_force()
            entry.event_generate('<Escape>', when='tail')
        else:
            button, = [widget for widget in buttons.winfo_children() if widget.cget('text') == action]
            button.invoke()

    def perform(name, action=None, *, field='', text='', expires=False, delay_ms=100):
        def ask(prompt, target, deadline, *, revoked):
            deadline = min(deadline, time.monotonic() + 1)
            if action:
                dialogs.root.after(delay_ms, lambda: interact(action, field, text))
            return (dialogs.ask_field if field else dialogs.ask_open)(prompt, target, deadline, revoked=revoked)

        params = {}
        if field:
            ref = next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id') == field)
            params = {'session': session, 'ref': ref}
        waiting = Mock()
        with patch('webbrowser.open', return_value=True) as opened:
            result = request(client, name, params, ENTRY, ask_field=ask, ask_open=ask,
                             responsive=True, on_waiting=waiting)
        waiting.assert_called_once_with()
        if name == URL and action == 'Open browser':
            opened.assert_called_once_with(ENTRY, new=2)
        else:
            opened.assert_not_called()
        expected = 'cancelled' if expires or action in ('escape', 'Cancel') else {
            'enter': 'filled', 'keypad-enter': 'filled', 'Skip': 'declined', 'Decline': 'declined',
            'Open browser': 'accepted_external', 'repeat-return': 'declined',
        }[action]
        check('dialog ' + (action or 'timer'), result == expected and not dialogs.root.winfo_children())

    try:
        started = time.monotonic()
        perform(FORM, 'enter', field='email', text=CANARY, delay_ms=400)
        check('user may wait longer than the execution budget before pressing Enter',
              time.monotonic() - started >= 0.35)
        fresh = json.loads(client.tool('rook_snapshot', {'session': session}))
        check('dialog filled selected input', any(n.get('value') == CANARY for n in fresh['page']['snapshot']['nodes']))
        page = fresh
        perform(URL, 'repeat-return')
        check('browser prompt starts on neutral focus with remaining time',
              observed == [(True, ['Time left 0:01'])])
        perform(FORM, 'Skip', field='organization')
        perform(FORM, 'escape', field='organization', text='discard')
        perform(FORM, 'Cancel', field='organization', text='discard')
        perform(URL, 'Cancel')
        perform(FORM, field='organization', expires=True)
        perform(URL, 'Decline')
        perform(URL, 'Open browser')
        perform(FORM, 'keypad-enter', field='email', text=CANARY)
        page = json.loads(client.tool('rook_snapshot', {'session': session}))
        org = next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id') == 'organization')

        def ask_until_navigation(prompt, title, deadline, *, revoked):
            def navigate():
                client.tool('rook_navigate', {'session': session, 'url': origin + '/revoked'})
            dialogs.root.after(100, navigate)
            return dialogs.ask_field(prompt, title, min(deadline, time.monotonic()+3), revoked=revoked)

        with patch.object(client, 'send', wraps=client.send) as send:
            state = request(client, FORM, {'session': session, 'ref': org},
                            ask_field=ask_until_navigation, responsive=True)
        check('server revocation dismisses dialog without a reply',
              state == 'field_unavailable' and not dialogs.root.winfo_children()
              and all('result' not in call.args[0] for call in send.call_args_list))
    finally:
        dialogs.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--dialog', action='store_true', help='Exercise Tk windows on the local desktop')
    args = parser.parse_args()
    binary = args.rook.resolve(strict=True)
    checks = []

    def check(label, condition):
        if not condition:
            raise RuntimeError(label)
        checks.append(label)

    def pins():
        examples = Path(__file__).resolve().parents[1] / 'examples'
        inputs = [binary, binary.with_name('rook-worker'), Path(__file__), Path(__file__).with_name('mcp_client.py'),
                  examples / 'interactive.py', examples / 'interaction_dialog.py']
        return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}

    before = pins()
    terminal_checks(check)
    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        origin = f'http://127.0.0.1:{server.server_port}'
        cmd = [str(binary), 'mcp', '--allow-loopback-origin', origin]
        caps = {'elicitation': {'form': {}, 'url': {}}}
        for cap, extra, expected in [({}, ['--user-flow-url', ENTRY], set()), (caps, [], {FORM}),
                                     ({'elicitation': {'url': {}}}, ['--user-flow-url', ENTRY], {URL})]:
            c = McpClient(cmd + extra)
            try:
                check('capability ' + str(sorted(expected)), initialize(c, cap) & {FORM, URL} == expected)
            finally:
                c.close()

        terminal = [sys.executable, 'examples/interactive.py', str(binary)]
        for label, options, answers, statuses in [
            ('local demo', ['--demo'], f'Hà\n{CANARY}\n\n', ['filled', 'filled', 'declined']),
            ('stop demo', ['--demo'], f'/cancel\n{CANARY}\n\n', ['cancelled']),
            ('cancel external', ['--user-flow-url', ENTRY], '/cancel\n', ['cancelled']),
        ]:
            run = subprocess.run(terminal + options, input=answers, text=True, capture_output=True, timeout=15)
            check(label, run.returncode == 0 and not run.stderr and CANARY not in run.stdout
                  and 'Hà' not in run.stdout and [line.rsplit(' > ', 1)[-1] for line in run.stdout.splitlines()
                                                if ' > ' in line] == statuses)
            if options == ['--demo']:
                count = len(statuses)
                check(label + ' includes only requested steps',
                      run.stdout.count('Local demo · Field ') == count
                      and all(f'Field {step} of 3' in run.stdout for step in range(1, count + 1)))
                check(label + ' ends with a value-free summary',
                      run.stdout.endswith(f"Demo closed. Filled {statuses.count('filled')}, "
                                          f"skipped {statuses.count('declined')}, unavailable 0. "
                                          "No form was submitted.\n"))
        run = subprocess.run(terminal+['--page', origin, '--allow-loopback-origin', origin,
                                      '--field', 'given-name', '--field', 'email'], input='Hà\n\n',
                             text=True, capture_output=True, timeout=15)
        check('terminal Enter and skip', run.returncode == 0 and 'filled' in run.stdout and 'declined' in run.stdout
              and 'Hà' not in run.stdout and not run.stderr)
        run = subprocess.run(terminal+['--user-flow-url', ENTRY], input='n\n',
                             text=True, capture_output=True, timeout=15)
        check('terminal denies external flow', run.returncode == 0 and 'declined' in run.stdout and not run.stderr)
        c = McpClient(cmd + ['--user-flow-url', ENTRY])

        def take():
            event = c.responses.get(timeout=8)
            if isinstance(event, Exception):
                raise event
            return event[0]

        def call(name, **kw):
            return json.loads(c.tool('rook_' + name, kw))

        def ref(page, field='email'):
            return next(n['ref'] for n in page['page']['snapshot']['nodes'] if n['attributes'].get('id') == field)

        def begin(name, *, progress_token=None, **kw):
            c.seq += 1
            params = {'name': name, 'arguments': kw}
            if progress_token is not None:
                params['_meta'] = {'progressToken': progress_token}
            c.send({'jsonrpc': '2.0', 'method': 'tools/call', 'id': c.seq,
                    'params': params})
            return c.seq, take()

        def cancelled(prompt):
            message = take()
            check('MCP cancels the outstanding elicitation',
                  message['method'] == 'notifications/cancelled'
                  and message['params']['requestId'] == prompt['id']
                  and CANARY not in str(message))

        def answer(prompt, action, content=None):
            data = {'action': action}
            if content is not None:
                data['content'] = content
            c.send({'jsonrpc': '2.0', 'id': prompt['id'], 'result': data})

        def outcome(reply, request, expected, failed=False):
            check(expected, reply['id'] == request and reply['result']['isError'] is failed
                  and json.loads(reply['result']['content'][0]['text']) == {'status': expected}
                  and CANARY not in json.dumps(reply))

        try:
            check('both modes', initialize(c, caps) & {FORM, URL} == {FORM, URL})
            page = call('session_create', url=origin)
            sid = page['session']
            second = call('session_create', url=origin)['session']
            for field in ('password', 'otp', 'login', 'disabled', 'readonly'):
                seq, reply = begin(FORM, session=sid, ref=ref(page, field))
                outcome(reply, seq, 'field_unavailable', True)
            seq, reply = begin(FORM, session=second, ref=ref(page))
            outcome(reply, seq, 'field_unavailable', True)
            for action in ('cancel', 'decline'):
                seq, prompt = begin(FORM, session=sid, ref=ref(page))
                check('origin, fixed label and schema', prompt['method'] == 'elicitation/create'
                      and origin in prompt['params']['message'] and 'untrusted' not in str(prompt)
                      and prompt['params']['requestedSchema']['properties']['value']['title'] == 'Email address')
                answer(prompt, action)
                outcome(take(), seq, 'cancelled' if action == 'cancel' else 'declined')
            seq, prompt = begin(FORM, session=sid, ref=ref(page))
            answer({'id': 'unrelated'}, 'accept', {'value': CANARY})
            check('ping during prompt', c.call('ping')['result'] == {})
            other, reply = begin(URL)
            outcome(reply, other, 'prompt_pending', True)
            check('other session live', call('snapshot', session=second)['page']['ok'])
            c.send({'jsonrpc': '2.0', 'method': 'notifications/cancelled', 'params': {'requestId': seq}})
            cancelled(prompt)
            answer(prompt, 'accept', {'value': CANARY})
            check('no replay after cancellation', c.call('ping')['result'] == {})
            seq, waiting = begin(FORM, session=sid, ref=ref(page), progress_token='registration')
            check('progress is opt-in and targets the original call',
                  waiting['method'] == 'notifications/progress'
                  and waiting['params']['progressToken'] == 'registration'
                  and waiting['params']['progress'] == 1
                  and origin not in str(waiting) and CANARY not in str(waiting))
            answer(take(), 'decline')
            outcome(take(), seq, 'declined')
            seq, prompt = begin(URL, progress_token={})
            check('invalid progress token emits no notification', prompt['method'] == 'elicitation/create')
            answer(prompt, 'decline')
            outcome(take(), seq, 'declined')
            for bad in ('', 'x'*257, 'a\nb', 42):
                seq, prompt = begin(FORM, session=sid, ref=ref(page))
                answer(prompt, 'accept', {'value': bad})
                outcome(take(), seq, 'invalid_reply', True)
            seq, prompt = begin(FORM, session=sid, ref=ref(page))
            page = call('navigate', session=sid, url=origin + '/next')
            cancelled(prompt)
            outcome(take(), seq, 'field_unavailable', True)
            answer(prompt, 'accept', {'value': CANARY})
            check('navigation revocation drops stale answer', c.call('ping')['result'] == {})
            seq, prompt = begin(FORM, session=sid, ref=ref(page, 'hidden'))
            answer(prompt, 'accept', {'value': CANARY})
            outcome(take(), seq, 'fill_failed', True)
            page = call('snapshot', session=sid)
            check('no unintended writes', CANARY not in str(page))
            for key in FIELDS:
                seq, prompt = begin(FORM, session=sid, ref=ref(page, key))
                value = CANARY if key == 'email' else ('12345' if key == 'tel' else 'Hà')
                answer(prompt, 'accept', {'value': value})
                outcome(take(), seq, 'filled')
                answer(prompt, 'accept', {'value': 'duplicate'})
                page = call('snapshot', session=sid)
                check('native field ' + key, any(n.get('value') == value and n['attributes'].get('id') == key
                      for n in page['page']['snapshot']['nodes']) and page['page']['snapshot']['title'] != 'submitted')
            check('value stays in chosen session', CANARY not in str(call('snapshot', session=second)))
            mock = call('load', session=second, html=HTML, url=ENTRY)
            seq, reply = begin(FORM, session=second, ref=ref(mock))
            outcome(reply, seq, 'field_unavailable', True)
            seq, reply = begin(URL, url=origin)
            check('no caller URL', reply['error']['code'] == -32602)
            for with_content in (True, False):
                seq, prompt = begin(URL)
                params = prompt['params']
                check('fixed identity URL', params['url'] == ENTRY and params['mode'] == 'url'
                      and params['elicitationId'] and 'requestedSchema' not in params)
                answer(prompt, 'accept', {'value': CANARY} if with_content else None)
                outcome(take(), seq, 'invalid_reply' if with_content else 'accepted_external', with_content)
            if args.dialog:
                dialog_checks(check, c, second, call('navigate', session=second, url=origin), origin)
            for s in (sid, second):
                call('session_close', session=s)
        finally:
            c.close()
            server.shutdown()
            thread.join()
        check('quiet diagnostics', not c.stderr_tail)
        check('stable inputs', before == pins())
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({'checks': checks, 'passed': len(checks), 'pins': before}, indent=2)+'\n')
    print(len(checks), 'checks passed')


if __name__ == '__main__':
    main()
