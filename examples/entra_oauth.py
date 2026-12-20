#!/usr/bin/env python3
"""Trusted desktop MCP host for Microsoft Entra device authorization."""
import argparse
from pathlib import Path
from queue import Empty, SimpleQueue
import re
import sys
from threading import Event, Thread
import time
from uuid import UUID

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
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
    if state != 'accepted_external':
        return state

    report('browser_opened')

    def poll(cancelled):
        if cancelled():
            return 'cancelled'
        if time.monotonic() >= deadline:
            return 'expired'
        result = app.acquire_token_by_device_flow(
            flow, exit_condition=lambda _: cancelled() or time.monotonic() >= deadline)
        if cancelled():
            return 'cancelled'
        if time.monotonic() >= deadline:
            return 'expired'
        if 'error' in result:
            return PROVIDER_ERRORS.get(result['error'], 'provider_error')
        token = result.get('access_token')
        return 'authorized' if isinstance(token, str) and token else 'provider_error'

    return await_provider(code, deadline, poll)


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

        def ask(message, url, consent_deadline):
            return dialogs.ask_open(message, url, min(deadline, consent_deadline))

        return request(client, 'rook_open_user_flow', {}, entry, ask_open=ask)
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
                          'Keep this window open until your connection is confirmed.',
              justify='left').pack(anchor='w')
    value = tk.StringVar(master=window, value=code)
    ttk.Entry(frame, textvariable=value, state='readonly', justify='center', width=22).pack(pady=14)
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
        if time.monotonic() >= deadline:
            finish('expired')
            return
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
    timer = root.after(100, check)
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
