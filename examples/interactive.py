#!/usr/bin/env python3
"""Trusted MCP host for contact details and browser-based sign-in."""
import argparse
from contextlib import contextmanager, ExitStack
import json
import os
from queue import Empty
import select
from pathlib import Path
import sys
import time
import webbrowser

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
from mcp_client import McpClient


def read_answer(message, deadline, revoked=None):
    """Read exactly one bounded line on the macOS terminal or a pipe."""
    print(message, end='', flush=True)
    stream = sys.stdin
    fd = stream.fileno()
    data = bytearray()
    # One Unicode scalar takes up to four UTF-8 bytes. Leave the next
    # response in the kernel so select can see it on the next prompt.
    while len(data) <= 4 * 256:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or (revoked and revoked()):
            if stream.isatty():
                import termios
                termios.tcflush(fd, termios.TCIFLUSH)
            print(flush=True)
            return None
        if not select.select([fd], [], [], min(remaining, 0.1) if revoked else remaining)[0]:
            continue
        char = os.read(fd, 1)
        if not char:
            raise EOFError
        if char == b'\n':
            return data.removesuffix(b'\r').decode('utf-8')
        data.extend(char)
    raise ValueError('Response too long')


def ask_terminal_field(message, title, deadline, *, revoked=None):
    print(message, flush=True)
    value = read_answer(f'{title} (Enter to share, blank to skip, /cancel to stop) > ', deadline, revoked)
    return None if value is None or value.strip() == '/cancel' else value


def ask_terminal_open(message, entry, deadline, *, revoked=None):
    print(message, flush=True)
    value = read_answer(f'Open {entry} in your browser? [y/N, /cancel to stop] > ', deadline, revoked)
    return None if value is None or value.strip() == '/cancel' else value.lower() == 'y'


def event_from(reply):
    if isinstance(reply, Exception):
        raise reply
    event, _ = reply
    if not isinstance(event, dict) or event.get('jsonrpc') != '2.0':
        raise RuntimeError('Unexpected MCP frame')
    return event


def receive(client):
    return event_from(client.responses.get(timeout=15))


def prompt_status(result, name, sent_action):
    """Only acknowledge an action sent by this host. OAuth completion belongs to the provider."""
    if not isinstance(result, dict) or type(result.get('isError', False)) is not bool:
        return 'invalid_reply'
    content = result.get('content')
    if not isinstance(content, list) or len(content) != 1 or not isinstance(content[0], dict):
        return 'invalid_reply'
    text = content[0].get('text')
    if content[0].get('type', 'text') != 'text' or not isinstance(text, str) or len(text) > 128:
        return 'invalid_reply'
    try:
        reply = json.loads(text)
    except ValueError:
        return 'invalid_reply'
    if not isinstance(reply, dict) or reply.keys() != {'status'}:
        return 'invalid_reply'
    state = reply['status']
    if state in ('expired', 'cancelled', 'unavailable', 'prompt_pending', 'invalid_reply'):
        return state
    if name == 'rook_request_input' and state in ('field_unavailable', 'fill_failed'):
        return state
    if result.get('isError'):
        return 'invalid_reply'
    if sent_action == 'decline' and state == 'declined':
        return state
    if sent_action == 'accept' and (name, state) in (
            ('rook_request_input', 'filled'), ('rook_open_user_flow', 'accepted_external')):
        return state
    return 'invalid_reply'


def request(client, name, arguments, entry=None, *, ask_field=ask_terminal_field,
            ask_open=ask_terminal_open, responsive=False, on_waiting=None, provider_deadline=None):
    now = time.monotonic()
    deadline = now + 120
    if provider_deadline is not None:
        deadline = min(deadline, provider_deadline)
        if now >= deadline:
            return 'expired'
    sent_action = None
    expired = False
    client.seq += 1
    seq = client.seq
    params = {'name': name, 'arguments': arguments}
    if on_waiting:
        params['_meta'] = {'progressToken': seq}
    client.send({'jsonrpc': '2.0', 'id': seq, 'method': 'tools/call', 'params': params})
    event = receive(client)
    if (on_waiting and event.get('method') == 'notifications/progress'
            and event.get('params', {}).get('progressToken') == seq):
        on_waiting()
        event = receive(client)
    if event.get('method') == 'elicitation/create':
        prompt_id = event['id']
        revoked_by_server = False
        early_result = None

        def is_cancellation(frame):
            return (frame.get('method') == 'notifications/cancelled'
                    and frame.get('params', {}).get('requestId') == prompt_id)

        def revoked():
            nonlocal early_result, revoked_by_server
            if early_result or revoked_by_server:
                return True
            try:
                update = event_from(client.responses.get_nowait())
            except Empty:
                return False
            if is_cancellation(update):
                revoked_by_server = True
            elif update.get('id') == seq and 'result' in update:
                early_result = update
            else:
                raise RuntimeError('Unexpected MCP frame during consent')
            return True

        options = {'revoked': revoked} if responsive else {}
        params = event['params']
        answer = {'action': 'decline'}
        cancelled = False
        if params['mode'] == 'form' and name == 'rook_request_input':
            title = params['requestedSchema']['properties']['value']['title']
            value = ask_field(params['message'], title, deadline, **options)
            cancelled = value is None
            if value and value.strip():
                answer = {'action': 'accept', 'content': {'value': value}}
        elif (name == 'rook_open_user_flow' and params['mode'] == 'url'
              and entry and params['url'] == entry):
            approved = ask_open(params['message'], entry, deadline, **options)
            cancelled = approved is None
            if approved is True:
                answer = {'action': 'accept'}
        # A custom dialog can outlive the permission window.
        expired = time.monotonic() >= deadline
        if cancelled or expired:
            answer = {'action': 'cancel'}
        if not responsive or not revoked():
            client.send({'jsonrpc': '2.0', 'id': prompt_id, 'result': answer})
            sent_action = answer['action']
        event = early_result or receive(client)
        if is_cancellation(event):
            sent_action = None
            event = receive(client)
    if event.get('id') != seq or 'result' not in event:
        raise RuntimeError('Unexpected MCP response')
    if expired:
        return 'expired'
    state = prompt_status(event['result'], name, sent_action)
    if state == 'accepted_external':
        if time.monotonic() >= deadline:
            return 'expired'
        if not webbrowser.open(entry, new=2):
            return 'open_failed'
    return state


@contextmanager
def demo_origin():
    """Serve a disposable form with no scripts, submit controls or storage."""
    from http.server import BaseHTTPRequestHandler, HTTPServer
    from threading import Thread

    body = b'''<!doctype html><title>Rook registration demo</title>
        <form><label>First name <input autocomplete="given-name"></label>
        <label>Email <input type="email" autocomplete="email"></label>
        <label>Organization <input autocomplete="organization"></label></form>'''

    class Demo(BaseHTTPRequestHandler):
        timeout = 2

        def log_message(self, *args):
            pass

        def do_GET(self):
            if self.path != '/register' or self.headers.get_all('Host') != [host]:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(body)))
            self.send_header('Content-Security-Policy', "default-src 'none'; form-action 'none'")
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(body)

    with HTTPServer(('127.0.0.1', 0), Demo) as server:
        host = f'127.0.0.1:{server.server_port}'
        worker = Thread(target=server.serve_forever, args=(0.05,), daemon=True)
        worker.start()
        try:
            yield 'http://' + host
        finally:
            server.shutdown()
            worker.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--demo', action='store_true', help='Practice on a temporary local registration form')
    mode.add_argument('--page', help='Trusted HTTPS registration form')
    mode.add_argument('--user-flow-url', help='Trusted HTTPS application login entry point')
    parser.add_argument('--field', choices=['name', 'given-name', 'family-name', 'email', 'tel', 'organization'],
                        action='append', help='Request this autocomplete field, repeat for several fields')
    parser.add_argument('--allow-loopback-origin', help='Only for your own local test page')
    parser.add_argument('--dialog', action='store_true', help='Show user prompts in a local window (requires Tk 8.6)')
    args = parser.parse_args()
    if args.demo and args.allow_loopback_origin:
        parser.error('--demo selects its own loopback origin')
    with ExitStack() as stack:
        if args.demo:
            args.allow_loopback_origin = stack.enter_context(demo_origin())
            args.page = args.allow_loopback_origin + '/register'
            args.field = args.field or ['given-name', 'email', 'organization']
            print('Local demo. Use fictional contact details. No form will be submitted.', flush=True)
        run_host(args, parser)


def run_host(args, parser):
    dialogs = None
    if args.dialog:
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        try:
            from interaction_dialog import Dialogs
            dialogs = Dialogs()
        except (ImportError, RuntimeError):
            parser.exit(2, 'Desktop prompts require a Python with Tk 8.6 and a local display.\n')
    prompt_options = {'responsive': True}
    if dialogs:
        prompt_options.update(ask_field=dialogs.ask_field, ask_open=dialogs.ask_open)
    command = [str(args.rook.resolve()), 'mcp']
    if args.allow_loopback_origin:
        command += ['--allow-loopback-origin', args.allow_loopback_origin]
    if args.user_flow_url:
        command += ['--user-flow-url', args.user_flow_url]
    try:
        interact(McpClient(command), args, prompt_options)
    finally:
        if dialogs:
            dialogs.close()


def interact(client, args, prompt_options):
    try:
        reply = client.call('initialize', {
            'protocolVersion': '2025-11-25',
            'capabilities': {'elicitation': {'form': {}, 'url': {}}},
            'clientInfo': {'name': 'Rook interactive host', 'version': '1'},
        })
        if 'error' in reply or reply.get('result', {}).get('protocolVersion') != '2025-11-25':
            print('unavailable', flush=True)
            return
        client.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
        if args.user_flow_url:
            state = request(client, 'rook_open_user_flow', {}, args.user_flow_url, **prompt_options)
            print('browser_opened' if state == 'accepted_external' else state, flush=True)
            return
        session = json.loads(client.tool('rook_session_create', {'url': args.page}))['session']
        fields = args.field or ['email']
        demo = args.demo
        outcomes = []
        for position, field in enumerate(fields, 1):
            options = prompt_options
            if demo:
                ask = prompt_options.get('ask_field', ask_terminal_field)
                heading = f'Local demo · Field {position} of {len(fields)} · Use fictional details only.'

                def demo_prompt(message, *args, **kwargs):
                    return ask(f'{heading}\n\n{message}', *args, **kwargs)

                options = dict(prompt_options, ask_field=demo_prompt)
            state = request_contact(client, session, field, options)
            outcomes.append(state)
            print(state if state != 'missing' else f'No eligible {field} input.', flush=True)
            if state not in ('filled', 'declined', 'missing'):
                break
        client.tool('rook_session_close', {'session': session})
        if demo:
            print(f"Demo closed. Filled {outcomes.count('filled')}, skipped {outcomes.count('declined')}, "
                  f"unavailable {outcomes.count('missing')}. No form was submitted.", flush=True)
    finally:
        client.close(strict=False)


def request_contact(client, session, field, options):
    params = {'session': session}
    while True:
        page = json.loads(client.tool('rook_snapshot', params))['page']['snapshot']
        target = next((node for node in page['nodes'] if node.get('contact_field') == field), None)
        if target:
            return request(client, 'rook_request_input', {'session': session, 'ref': target['ref']}, **options)
        if not page.get('next_cursor'):
            return 'missing'
        params['cursor'] = page['next_cursor']


if __name__ == '__main__':
    try:
        main()
    except (KeyboardInterrupt, EOFError):
        sys.exit('Cancelled.')
    except Exception:
        # Never print a raw frame or page data in a terminal failure.
        sys.exit('Interaction failed. Check the trusted URL, client configuration and field.')
