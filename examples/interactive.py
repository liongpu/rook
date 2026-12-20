#!/usr/bin/env python3
"""Trusted MCP host for contact details and browser-based sign-in."""
import argparse
import json
import os
import select
from pathlib import Path
import sys
import time
import webbrowser

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
from mcp_client import McpClient


def read_answer(message, deadline):
    """Read exactly one bounded line on the macOS terminal or a pipe."""
    print(message, end='', flush=True)
    stream = sys.stdin
    fd = stream.fileno()
    data = bytearray()
    # One Unicode scalar takes up to four UTF-8 bytes. Leave the next
    # response in the kernel so select can see it on the next prompt.
    while len(data) <= 4 * 256:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([fd], [], [], remaining)[0]:
            if stream.isatty():
                import termios
                termios.tcflush(fd, termios.TCIFLUSH)
            print(flush=True)
            return None
        char = os.read(fd, 1)
        if not char:
            raise EOFError
        if char == b'\n':
            return data.removesuffix(b'\r').decode('utf-8')
        data.extend(char)
    raise ValueError('Response too long')


def ask_terminal_field(message, title, deadline):
    print(message, flush=True)
    return read_answer(f'{title} (Enter to share, blank to skip) > ', deadline)


def ask_terminal_open(message, entry, deadline):
    print(message, flush=True)
    value = read_answer(f'Open {entry} in your browser? [y/N] ', deadline)
    return None if value is None else value.lower() == 'y'


def receive(client):
    reply = client.responses.get(timeout=15)
    if isinstance(reply, Exception):
        raise reply
    event, _ = reply
    if not isinstance(event, dict) or event.get('jsonrpc') != '2.0':
        raise RuntimeError('Unexpected MCP frame')
    return event


def request(client, name, arguments, entry=None, *, ask_field=ask_terminal_field,
            ask_open=ask_terminal_open):
    deadline = time.monotonic() + 120
    open_requested = False
    expired = False
    client.seq += 1
    seq = client.seq
    client.send({'jsonrpc': '2.0', 'id': seq, 'method': 'tools/call',
                 'params': {'name': name, 'arguments': arguments}})
    event = receive(client)
    if event.get('method') == 'elicitation/create':
        params = event['params']
        answer = {'action': 'decline'}
        cancelled = False
        if params['mode'] == 'form' and name == 'rook_request_input':
            title = params['requestedSchema']['properties']['value']['title']
            value = ask_field(params['message'], title, deadline)
            cancelled = value is None
            if value and value.strip():
                answer = {'action': 'accept', 'content': {'value': value}}
        elif (name == 'rook_open_user_flow' and params['mode'] == 'url'
              and entry and params['url'] == entry):
            approved = ask_open(params['message'], entry, deadline)
            cancelled = approved is None
            if approved is True:
                open_requested = True
                answer = {'action': 'accept'}
        # A custom dialog can outlive the permission window.
        expired = time.monotonic() >= deadline
        if cancelled or expired:
            open_requested = False
            answer = {'action': 'cancel'}
        client.send({'jsonrpc': '2.0', 'id': event['id'], 'result': answer})
        event = receive(client)
    if event.get('id') != seq or 'result' not in event:
        raise RuntimeError('Unexpected MCP response')
    result = event['result']
    state = json.loads(result['content'][0]['text'])['status']
    if expired:
        return 'expired'
    if state == 'accepted_external':
        if not open_requested or result.get('isError'):
            raise RuntimeError('Unexpected approval')
        if time.monotonic() >= deadline:
            return 'expired'
        if not webbrowser.open(entry, new=2):
            return 'open_failed'
    return state


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--page', help='Trusted HTTPS registration form')
    mode.add_argument('--user-flow-url', help='Trusted HTTPS application login entry point')
    parser.add_argument('--field', choices=['name', 'given-name', 'family-name', 'email', 'tel', 'organization'],
                        action='append', help='Request this autocomplete field, repeat for several fields')
    parser.add_argument('--allow-loopback-origin', help='Only for your own local test page')
    parser.add_argument('--dialog', action='store_true', help='Show user prompts in a local window (requires Tk 8.6)')
    args = parser.parse_args()
    dialogs = None
    if args.dialog:
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        try:
            from interaction_dialog import Dialogs
            dialogs = Dialogs()
        except (ImportError, RuntimeError):
            parser.exit(2, 'Desktop prompts require a Python with Tk 8.6 and a local display.\n')
    prompt_options = {'ask_field': dialogs.ask_field, 'ask_open': dialogs.ask_open} if dialogs else {}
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
        client.call('initialize', {'protocolVersion': '2025-11-25',
                                    'capabilities': {'elicitation': {'form': {}, 'url': {}}},
                                    'clientInfo': {'name': 'Rook interactive host', 'version': '1'}})
        client.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
        if args.user_flow_url:
            print(request(client, 'rook_open_user_flow', {}, args.user_flow_url, **prompt_options), flush=True)
            return
        session = json.loads(client.tool('rook_session_create', {'url': args.page}))['session']
        for field in args.field or ['email']:
            params = {'session': session}
            while True:
                page = json.loads(client.tool('rook_snapshot', params))['page']['snapshot']
                target = next((node for node in page['nodes'] if node.get('contact_field') == field), None)
                if target:
                    state = request(client, 'rook_request_input', {'session': session, 'ref': target['ref']},
                                    **prompt_options)
                    print(state, flush=True)
                    if state in ('expired', 'cancelled'):
                        return
                    break
                if not page.get('next_cursor'):
                    print(f'No eligible {field} input.')
                    break
                params['cursor'] = page['next_cursor']
        client.tool('rook_session_close', {'session': session})
    finally:
        client.close(strict=False)


if __name__ == '__main__':
    try:
        main()
    except (KeyboardInterrupt, EOFError):
        sys.exit('Cancelled.')
    except Exception:
        # Never print a raw frame or page data in a terminal failure.
        sys.exit('Interaction failed. Check the trusted URL, client configuration and field.')
