#!/usr/bin/env python3
"""Trusted desktop MCP host for Microsoft Entra device authorization."""
import argparse
from math import ceil
from pathlib import Path
from queue import Empty, SimpleQueue
import re
import sys
from threading import Event, Lock, Thread
import time
from uuid import UUID

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from entra_response import bearer_credentials
from interactive import McpClient, request

ENTRA_AUTHORITY = 'https://login.microsoftonline.com'
VERIFICATION_URLS = frozenset({
    'https://microsoft.com/devicelogin',
    'https://www.microsoft.com/devicelogin',
})
MAX_AUTH_SECONDS = 15 * 60
PROVIDER_ERRORS = {
    'access_denied': 'declined',
    'authorization_declined': 'declined',
    'expired_token': 'expired',
}


def authorize(app, approve_browser, await_provider, report=print):
    """Return a status while the trusted MSAL client owns provider responses and tokens."""
    flow = app.initiate_device_flow(scopes=['User.Read'])
    if not isinstance(flow, dict):
        return 'provider_error'
    entry, code = flow.get('verification_uri'), flow.get('user_code')
    device_code = flow.get('device_code')
    lifetime = flow.get('expires_in')
    if ('error' in flow or not isinstance(entry, str) or entry not in VERIFICATION_URLS
            or not isinstance(code, str) or not re.fullmatch(r'[A-Z0-9-]{4,20}', code)
            or not isinstance(device_code, str) or not device_code
            or type(lifetime) is not int or lifetime <= 0
            or type(flow.get('interval')) is not int or flow['interval'] <= 0):
        return 'provider_error'
    deadline = time.monotonic() + min(lifetime, MAX_AUTH_SECONDS)
    state = approve_browser(entry, deadline)
    if time.monotonic() >= deadline:
        return 'expired'
    if type(state) is not str:
        return 'provider_error'
    if state != 'accepted_external':
        return state if state in ('cancelled', 'declined', 'expired', 'open_failed',
                                  'unavailable', 'invalid_reply', 'prompt_pending') else 'provider_error'

    report('browser_opened')

    # The window can stop the operation. Only the provider exchange can
    # establish the outcome, and its callback belongs to this window alone.
    closed = Event()
    lock = Lock()
    started = False
    provider_status = None
    valid_until = deadline

    def poll(cancelled):
        nonlocal started, provider_status, valid_until
        with lock:
            if closed.is_set() or started:
                return 'cancelled'
            started = True

        def stopped():
            return closed.is_set() or cancelled()

        if stopped():
            return 'cancelled'
        if time.monotonic() >= deadline:
            return 'expired'
        result = app.acquire_token_by_device_flow(
            flow, exit_condition=lambda _: stopped() or time.monotonic() >= deadline)
        if stopped():
            return 'cancelled'
        now = time.monotonic()
        if now >= deadline:
            return 'expired'
        if not isinstance(result, dict):
            return 'provider_error'
        if 'error' in result:
            error = result['error']
            if not isinstance(error, str):
                return 'provider_error'
            provider_status = PROVIDER_ERRORS.get(error, 'provider_error')
            return provider_status
        credentials = bearer_credentials(result)
        if credentials is None:
            return 'provider_error'
        _, ttl = credentials
        valid_until = min(deadline, now + min(ttl, MAX_AUTH_SECONDS))
        provider_status = 'authorized'
        return provider_status

    try:
        state = await_provider(code, deadline, poll)
    finally:
        closed.set()
    if type(state) is not str:
        return 'provider_error'
    if state in ('cancelled', 'expired', 'provider_error'):
        return state
    if time.monotonic() >= valid_until:
        return 'expired'
    if provider_status in ('authorized', 'declined') and state == provider_status:
        return provider_status
    return 'provider_error'


def approve_mcp_browser(binary, dialogs, entry, deadline):
    client = McpClient([str(binary), 'mcp', '--user-flow-url', entry])
    try:
        reply = client.call('initialize', {
            'protocolVersion': '2025-11-25',
            'capabilities': {'elicitation': {'url': {}}},
            'clientInfo': {'name': 'Rook Entra desktop', 'version': '1'},
        })
        if reply.get('result', {}).get('protocolVersion') != '2025-11-25':
            return 'unavailable'
        client.send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})

        return request(client, 'rook_open_user_flow', {}, entry, ask_open=dialogs.ask_open,
                       responsive=True, provider_deadline=deadline)
    finally:
        client.close(strict=False)


def show_code(root, code, deadline, poll):
    import tkinter as tk
    from tkinter import ttk

    window = tk.Toplevel(root)
    window.title('Connect Microsoft Entra')
    window.resizable(False, False)
    frame = ttk.Frame(window, padding=20)
    frame.pack()
    ttk.Label(frame, text='Enter this code on the Microsoft page opened in your browser.\n'
                          'Keep this window open. Do not send the code to the agent.',
              justify='left').pack(anchor='w')
    value = tk.StringVar(master=window, value=code)
    ttk.Entry(frame, textvariable=value, state='readonly', justify='center', width=22).pack(pady=14)
    remaining = tk.StringVar(master=window)
    ttk.Label(frame, textvariable=remaining, width=44).pack(anchor='w', pady=(0, 12))
    cancelled = Event()
    responses = SimpleQueue()
    result = 'cancelled'

    def finish(status):
        nonlocal result
        result = status
        cancelled.set()
        window.destroy()

    def run():
        try:
            responses.put(poll(cancelled.is_set))
        except Exception:
            responses.put('provider_error')

    timer = None

    def check():
        nonlocal timer
        timer = None
        left = deadline - time.monotonic()
        if left <= 0:
            finish('expired')
            return
        seconds = ceil(left)
        remaining.set(f'Waiting for Microsoft · {seconds // 60}:{seconds % 60:02d} left')
        try:
            status = responses.get_nowait()
        except Empty:
            timer = root.after(100, check)
        else:
            finish(status)

    ttk.Button(frame, text='Cancel connection', command=lambda: finish('cancelled')).pack(anchor='e')
    window.protocol('WM_DELETE_WINDOW', lambda: finish('cancelled'))
    window.bind('<Escape>', lambda _: finish('cancelled'))
    Thread(target=run, daemon=True).start()
    timer = root.after(0, check)
    try:
        root.wait_window(window)
        return result
    finally:
        cancelled.set()
        if timer is not None:
            root.after_cancel(timer)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--tenant-id', required=True, type=UUID)
    parser.add_argument('--client-id', required=True, type=UUID)
    args = parser.parse_args()
    try:
        from msal import PublicClientApplication
        from interaction_dialog import Dialogs
    except ImportError:
        parser.exit(2, 'Install MSAL and use Python with Tk 8.6 for this example.\n')

    dialogs = Dialogs()
    try:
        app = PublicClientApplication(
            str(args.client_id), authority=f'{ENTRA_AUTHORITY}/{args.tenant_id}',
            timeout=5, exclude_scopes=['offline_access'], enable_pii_log=False)
        status = authorize(
            app,
            lambda entry, deadline: approve_mcp_browser(args.rook.resolve(), dialogs, entry, deadline),
            lambda code, deadline, poll: show_code(dialogs.root, code, deadline, poll),
            report=lambda status: print(status, flush=True),
        )
        print(status, flush=True)
        return 0 if status == 'authorized' else 1
    finally:
        dialogs.close()


if __name__ == '__main__':
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit('cancelled')
    except Exception:
        sys.exit('Connection failed. Check the app registration and local desktop configuration.')
