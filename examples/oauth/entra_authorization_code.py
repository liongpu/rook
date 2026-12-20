#!/usr/bin/env python3
"""Local MCP tool for a consented Microsoft Entra desktop OAuth exchange."""
import argparse
import asyncio
from contextlib import asynccontextmanager, redirect_stderr, redirect_stdout
from dataclasses import dataclass
import json
import logging
import os
from pathlib import Path
import select
import signal
import sys
import time
from uuid import UUID

from anyio import CancelScope, fail_after
from mcp.server.fastmcp import Context, FastMCP
from msal import BrowserInteractionTimeoutError, PublicClientApplication as EntraApp
import requests

sys.path.append(str(Path(__file__).resolve().parents[1]))
from interaction_dialog import Dialogs

ENTRA_AUTHORITY = 'https://login.microsoftonline.com'
GRAPH_SCOPE = 'https://graph.microsoft.com/User.Read'
GRAPH_ME = 'https://graph.microsoft.com/v1.0/me?$select=id'
MAX_GRAPH_RESPONSE = 4096
CONSENT_SECONDS = 60
CALLBACK_SECONDS = 120
PROCESS_SECONDS = CONSENT_SECONDS + CALLBACK_SECONDS + 20
STATUS_SECONDS = 10
GRAPH_OUTCOMES = frozenset({'authorized', 'connection_rejected', 'verification_unavailable'})
TERMINAL = GRAPH_OUTCOMES | {'declined', 'cancelled', 'expired', 'provider_error', 'unavailable'}


@dataclass(repr=False)
class Connection:
    token: str
    deadline: float

    def status(self):
        if time.monotonic() >= self.deadline:
            return 'expired'
        status = verify_connection(self.token)
        return 'expired' if time.monotonic() >= self.deadline else status


def verify_connection(token):
    """Confirm delegated access with one read-only Graph request."""
    try:
        with requests.get(
            GRAPH_ME, headers={'Authorization': f'Bearer {token}', 'Accept': 'application/json'},
            timeout=5, allow_redirects=False, stream=True,
        ) as response:
            if response.status_code in (401, 403):
                return 'connection_rejected'
            if (response.status_code != 200 or
                    response.headers.get('Content-Type', '').split(';', 1)[0].strip().lower()
                    != 'application/json'):
                return 'verification_unavailable'
            body = bytearray()
            for chunk in response.iter_content(chunk_size=1024):
                if len(body) + len(chunk) > MAX_GRAPH_RESPONSE:
                    return 'verification_unavailable'
                body.extend(chunk)
            profile = json.loads(body)
            if not isinstance(profile, dict) or not isinstance(profile.get('id'), str):
                return 'verification_unavailable'
            UUID(profile['id'])
    except (requests.RequestException, ValueError):
        return 'verification_unavailable'
    return 'authorized'


def authorize(app, emit, *, timeout=CALLBACK_SECONDS):
    """MSAL owns PKCE, state, loopback response processing and token redemption."""
    def before_browser(ui, **_):
        if ui != 'browser':
            raise RuntimeError('Unexpected provider UI')
        emit('browser_launch_requested')

    try:
        result = app.acquire_token_interactive(
            scopes=[GRAPH_SCOPE], timeout=timeout, on_before_launching_ui=before_browser,
            success_template='Sign-in response received. Return to Rook for the connection result.',
            error_template='Sign-in did not complete. Return to Rook.',
        )
    except BrowserInteractionTimeoutError:
        return 'expired', None

    error = result.get('error')
    if error in ('access_denied', 'authorization_declined'):
        return 'declined', None
    if error == 'abort':
        return 'cancelled', None
    if 'error' in result:
        return 'provider_error', None
    token = result.get('access_token')
    token_type = result.get('token_type')
    if not (isinstance(token, str) and token and isinstance(token_type, str)
            and token_type.lower() == 'bearer'):
        return 'provider_error', None
    lifetime = result.get('expires_in')
    if isinstance(lifetime, str) and lifetime.isascii() and lifetime.isdecimal() and len(lifetime) <= 9:
        lifetime = int(lifetime)
    if type(lifetime) is not int or lifetime <= 0:
        return 'provider_error', None
    connection = Connection(token, time.monotonic() + lifetime)
    emit('verifying_connection')
    status = connection.status()
    return status, connection if status == 'authorized' else None


def serve_connection(connection, emit):
    """Keep the credential in this child while the owning server's pipe is open."""
    stdin = sys.stdin.fileno()
    while (remaining := connection.deadline - time.monotonic()) > 0:
        ready, _, _ = select.select([stdin], [], [], remaining)
        if not ready or os.read(stdin, 64) != b'status\n':
            return
        status = connection.status()
        emit(status)
        if status in ('expired', 'connection_rejected'):
            return


def approve(tenant, client):
    dialogs = Dialogs()
    deadline = time.monotonic() + CONSENT_SECONDS
    try:
        allowed = dialogs.ask_open(
            f'Connect the configured Microsoft Entra app with delegated User.Read?\n'
            'Rook will verify access by reading your account ID from Microsoft Graph.\n'
            'The local connection ends when its access expires or the server closes.\n'
            f'Tenant {tenant}\nApplication {client}',
            ENTRA_AUTHORITY, deadline,
        )
    finally:
        dialogs.close()
    if time.monotonic() >= deadline:
        return 'expired'
    return {True: 'approved', False: 'declined', None: 'cancelled'}[allowed]


def run_worker(tenant, client):
    wire = sys.stdout
    def emit(status):
        print(status, file=wire, flush=True)

    logging.disable(logging.CRITICAL)
    emit('waiting_for_approval')
    # Keep provider diagnostics, URLs, callback values and tokens off stdio.
    with open(os.devnull, 'w') as quiet, redirect_stdout(quiet), redirect_stderr(quiet):
        connection = None
        try:
            status = approve(tenant, client)
            if status == 'approved':
                app = EntraApp(
                    str(client), authority=f'{ENTRA_AUTHORITY}/{tenant}',
                    timeout=5, exclude_scopes=['offline_access'], enable_pii_log=False,
                )
                status, connection = authorize(app, emit)
        except Exception:
            status = 'provider_error'
        emit(status)
        if connection is not None:
            serve_connection(connection, emit)


async def start_worker(command):
    with CancelScope(shield=True):
        return await asyncio.create_subprocess_exec(
            *command, stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL, start_new_session=True, limit=256,
        )


async def stop_worker(child):
    with CancelScope(shield=True):
        child.stdin.close()
        if child.returncode is None:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        await child.communicate()


async def wait_for_outcome(child, notify):
    stages = (
        ('waiting_for_approval', 'Waiting for local approval.'),
        ('browser_launch_requested', 'Opening the browser and waiting for the provider callback.'),
        ('verifying_connection', 'Checking read-only access to Microsoft Graph.'),
    )
    for index in range(len(stages) + 1):
        packet = await child.stdout.readline()
        if not packet.endswith(b'\n'):
            break
        status = packet[:-1].decode('ascii')
        if status in TERMINAL:
            if status in GRAPH_OUTCOMES and index != len(stages):
                break
            if status == 'authorized':
                return status
            if await child.stdout.read(1) or await child.wait() != 0:
                break
            return status
        if index == len(stages) or status != stages[index][0]:
            break
        await notify(index + 1, stages[index][1])
    return 'unavailable'


def make_server(command):
    connection = None
    active = False

    @asynccontextmanager
    async def lifespan(_server):
        try:
            yield
        finally:
            if connection is not None:
                await stop_worker(connection)

    server = FastMCP('Rook Entra authorization', lifespan=lifespan)

    @server.tool()
    async def rook_connect_entra(ctx: Context) -> dict[str, str]:
        """Ask the local user to authorize the configured Entra app in the system browser."""
        nonlocal active, connection
        if active:
            return {'status': 'busy'}
        if connection is not None and connection.returncode is None:
            return {'status': 'already_connected'}
        active = True
        child = None
        try:
            async def notify(step, message):
                await ctx.report_progress(step, total=3, message=message)

            if connection is not None:
                old, connection = connection, None
                await stop_worker(old)
            with fail_after(PROCESS_SECONDS):
                child = await start_worker(command)
                status = await wait_for_outcome(child, notify)
            if status == 'authorized':
                connection, child = child, None
        except TimeoutError:
            status = 'expired'
        except (OSError, ValueError):
            # Protocol or subprocess failure. SDK and provider details are private.
            status = 'unavailable'
        finally:
            try:
                if child is not None:
                    await stop_worker(child)
            finally:
                active = False
        return {'status': status}

    @server.tool()
    async def rook_entra_status() -> dict[str, str]:
        """Check read-only Graph access for the current local Entra connection."""
        nonlocal active, connection
        if active:
            return {'status': 'busy'}
        if connection is None:
            return {'status': 'not_connected'}
        active = True
        status = 'unavailable'
        try:
            with fail_after(STATUS_SECONDS):
                if connection.returncode is not None:
                    status = 'expired' if connection.returncode == 0 else 'unavailable'
                else:
                    connection.stdin.write(b'status\n')
                    await connection.stdin.drain()
                    packet = await connection.stdout.readline()
                    if packet == b'' and await connection.wait() == 0:
                        status = 'expired'
                    elif packet.endswith(b'\n'):
                        reply = packet[:-1].decode('ascii')
                        if reply in GRAPH_OUTCOMES or reply == 'expired':
                            status = reply
        except (TimeoutError, OSError, ValueError):
            pass
        finally:
            try:
                if status not in ('authorized', 'verification_unavailable'):
                    child, connection = connection, None
                    await stop_worker(child)
            finally:
                active = False
        return {'status': status}

    @server.tool()
    async def rook_disconnect_entra() -> dict[str, str]:
        """End the local Entra connection and discard its in-memory credential."""
        nonlocal active, connection
        if active:
            return {'status': 'busy'}
        if connection is None:
            return {'status': 'not_connected'}
        active = True
        child, connection = connection, None
        try:
            await stop_worker(child)
        finally:
            active = False
        return {'status': 'disconnected'}

    return server


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tenant-id', type=UUID, required=True)
    parser.add_argument('--client-id', type=UUID, required=True)
    parser.add_argument('--worker', action='store_true', help=argparse.SUPPRESS)
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.exit(2, 'This desktop example requires macOS.\n')
    if args.worker:
        run_worker(args.tenant_id, args.client_id)
        return
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--worker',
               '--tenant-id', str(args.tenant_id), '--client-id', str(args.client_id)]
    make_server(command).run(transport='stdio')


if __name__ == '__main__':
    main()
