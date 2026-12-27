#!/usr/bin/env python3
"""Check native snapshot paging and cursor expiry through the real MCP transport."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError

ROOT = Path(__file__).resolve().parents[1]
MDN_ELEMENTS = 'https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements'
MDN_HTML = 'https://developer.mozilla.org/en-US/docs/Web/HTML'
DENSE = ''.join(f'<button id="b{i}">Item {i}</button>' for i in range(1100))
ACTION = '<button id=finish onclick="document.getElementById(\'status\').textContent=\'Arrived\'">Finish</button>'


def session_tools(client, *, scripting_enabled=True):
    def call(name, **args):
        return json.loads(client.tool('rook_' + name, args))

    session = call('session_create', scripting_enabled=scripting_enabled)['session']
    return lambda name, **args: call(name, session=session, **args)


def expect_error(client, name, message, **args):
    reply = client.call('tools/call', {'name': 'rook_' + name, 'arguments': args})
    assert reply['result']['isError'], name
    error = json.loads(reply['result']['content'][0]['text'])
    assert message in (error.get('page', error)['error']), (name, error)
    return error


def check_fixture(client):
    a = session_tools(client)
    b = session_tools(client)
    first = a('load', html='<title>Dense</title>' + DENSE + ACTION +
              '<p id=status>Waiting</p><div hidden><button id=secret>Secret</button></div>')
    sid = first['session']
    first_snap = first['page']['snapshot']
    cursor = first_snap['next_cursor']
    assert 'Item 1099' in first_snap['text']
    assert 'Secret' not in first_snap['text']
    assert 'next_offset' not in first_snap
    other = b('load', html=DENSE)
    expect_error(client, 'snapshot', 'stale or foreign snapshot cursor',
                 session=other['session'], cursor=cursor)

    second = a('snapshot', cursor=cursor)
    expect_error(client, 'snapshot', 'stale or foreign snapshot cursor', session=sid, cursor=cursor)
    expect_error(client, 'click', 'stale or foreign reference',
                 session=sid, ref=first_snap['nodes'][0]['ref'])
    second_snap = second['page']['snapshot']
    third_snap = a('snapshot', cursor=second_snap['next_cursor'])['page']['snapshot']
    slices = [first_snap, second_snap, third_snap]
    sizes = [len(snap['nodes']) for snap in slices]
    assert sizes == [512, 512, 78], sizes
    assert not second_snap['text'] and not third_snap['text'] and 'next_cursor' not in third_snap
    assert [n['attributes']['id'] for s in slices for n in s['nodes']] == [
        *(f'b{i}' for i in range(1100)), 'finish', 'status']
    finish = next(n for n in third_snap['nodes'] if n['attributes']['id'] == 'finish')
    expect_error(client, 'click', 'stale or foreign reference',
                 session=other['session'], ref=finish['ref'])
    clicked = a('click', ref=finish['ref'])['page']['snapshot']
    assert 'Arrived' in clicked['text']
    expired = clicked['next_cursor']
    a('load', html=DENSE)
    expect_error(client, 'snapshot', 'stale or foreign snapshot cursor', session=sid, cursor=expired)

    # The broker still holds its current cursor while the worker changes the DOM
    # on a timer. Only the worker's revision check can reject this continuation.
    timed = a('load', html=DENSE + """<script>
setTimeout(()=>{ document.getElementById('b0').textContent='Timer changed'; },400)
</script>""")['page']
    time.sleep(.65)
    stale = expect_error(client, 'snapshot', 'stale snapshot cursor', session=sid,
                         cursor=timed['snapshot']['next_cursor'])['page']
    assert stale['realm_valid'] and stale['dom_revision'] > timed['dom_revision']
    fresh = a('snapshot')['page']['snapshot']
    assert 'Timer changed' in fresh['text']
    assert a('snapshot', cursor=fresh['next_cursor'])['page']['snapshot']['nodes'][0]['attributes']['id'] == 'b512'

    # Quotes expand in both worker JSON and JSON-in-text. Primary preview and
    # attributes can approach their independent wire budgets together.
    summary = '"' * 66000 + 'Tail omitted'
    attrs = '&quot;' * 512
    wire_html = '<title>' + '界' * 1400 + '</title><p>' + summary + '</p>'
    wire_html += '<button aria-label="' + attrs + '">Large</button>'
    wire_html += '<button aria-label="' + attrs + '">' + '界' * 180 + '</button>'
    wire_html += ''.join(f"<button id='wire{i}' aria-label='" + '"' * 512 + "'>Large</button>"
                         for i in range(95))
    wire = a('load', html=wire_html)['page']['snapshot']
    frame_bytes = client.metrics[-1]['response_bytes']
    assert frame_bytes <= 512 * 1024
    assert wire['text_truncated'] and len(wire['text']) == 65536 and 'Tail omitted' not in wire['text']
    assert wire['title_truncated'] and len(wire['title'].encode()) == 4095
    assert len(wire['nodes']) < 97 and wire['next_cursor']
    seen = wire['nodes']
    while wire.get('next_cursor'):
        wire = a('snapshot', cursor=wire['next_cursor'])['page']['snapshot']
        seen.extend(wire['nodes'])
    assert len(seen) == 97 and len({node['id'] for node in seen}) == 97
    assert len(seen[1]['text']) == 160 and seen[1]['text'] == '界' * 160
    assert len(seen[-1]['attributes']['aria-label']) == 512
    assert a('extract', selector='#wire94')['page']['result'] == '["Large"]'
    source = 'document.getElementById("b0").textContent'
    a('load', html=DENSE)
    plain = a('evaluate', source=source)['page']
    default_bytes = client.metrics[-1]['response_bytes']
    snap = plain['snapshot']
    ref = snap['nodes'][0]['ref']
    cursor = snap['next_cursor']
    result_only = a('evaluate', source=source, capture_snapshot=False)['page']
    result_only_bytes = client.metrics[-1]['response_bytes']
    assert plain['result'] == result_only['result'] == 'Item 0'
    assert plain['dom_revision'] == result_only['dom_revision']
    assert result_only['document_complete'] and result_only['realm_valid']
    assert 'snapshot' not in result_only and result_only_bytes < default_bytes
    expect_error(client, 'click', 'stale or foreign reference', session=sid, ref=ref)
    expect_error(client, 'snapshot', 'stale or foreign snapshot cursor', session=sid, cursor=cursor)
    fresh = a('snapshot')['page']['snapshot']
    assert fresh['next_cursor'] != cursor and fresh['nodes'][0]['ref'] != ref
    a('session_close')
    b('session_close')
    return {'correct': True, 'count_limited_pages': sizes, 'wire_limited_nodes': len(seen),
            'large_first_frame_bytes': frame_bytes, 'background_revision_rejected': True,
            'foreign_and_replayed_cursors_rejected': True, 'old_and_foreign_refs_rejected': True,
            'page_replacement_revoked_cursor': True, 'native_click_beyond_element_1024': True,
            'evaluate_snapshot_optout': {'response_bytes_default': default_bytes,
                                         'response_bytes_optout': result_only_bytes,
                                         'stale_ref_and_cursor_rejected': True}}


def check_live(client):
    results = []
    for url, title in [(MDN_ELEMENTS, 'HTML elements reference'), (MDN_HTML, 'HyperText Markup Language')]:
        tool = session_tools(client, scripting_enabled=False)
        try:
            options = {'capture_snapshot': False} if url == MDN_HTML else {}
            first = tool('navigate', url=url, **options)['page']
            assert first['http_status'] == 200 and first['document_complete'] and first['realm_valid']
            optout = None
            if options:
                assert 'snapshot' not in first
                source = 'document.title'
                default = tool('evaluate', source=source)['page']
                default_bytes = client.metrics[-1]['response_bytes']
                lean = tool('evaluate', source=source, capture_snapshot=False)['page']
                lean_bytes = client.metrics[-1]['response_bytes']
                assert lean['result'] == default['result'] and title in lean['result']
                assert 'snapshot' in default and 'snapshot' not in lean and lean_bytes < default_bytes
                optout = {'navigate_complete_without_snapshot': True,
                          'evaluate_response_bytes_default': default_bytes,
                          'evaluate_response_bytes_optout': lean_bytes}
                snap = tool('snapshot')['page']['snapshot']
            else:
                snap = first['snapshot']
            assert title in snap['title'] and snap['next_cursor']
            snapshot_title = snap['title']
            summary = snap['text']
            rows = []
            ids = set()
            while True:
                nodes = snap['nodes']
                ids.update(node['id'] for node in nodes)
                rows.append(len(nodes))
                if not snap.get('next_cursor'):
                    break
                snap = tool('snapshot', cursor=snap['next_cursor'])['page']['snapshot']
            assert len(ids) == sum(rows) > 512
            result = {'correct': True, 'url': first['url'], 'http_status': first['http_status'],
                      'title': snapshot_title, 'nodes_by_page': rows,
                      'summary_sha256': hashlib.sha256(summary.encode()).hexdigest(),
                      'warnings': first.get('warnings', [])}
            if optout:
                result['snapshot_optout'] = optout
            if url == MDN_ELEMENTS:
                href = '/en-US/docs/Web/HTML/Reference/Elements/wbr'
                target = next(node for node in snap['nodes'] if node['attributes'].get('href') == href)
                clicked = tool('click', ref=target['ref'])['page']
                assert clicked['url'] == 'https://developer.mozilla.org' + href
                assert clicked['http_status'] == 200 and clicked['document_complete'] and clicked['realm_valid']
                assert '<wbr>' in clicked['snapshot']['title']
                result['clicked'] = {'url': clicked['url'], 'http_status': clicked['http_status'],
                                     'title': clicked['snapshot']['title'], 'warnings': clicked.get('warnings', [])}
            results.append(result)
        finally:
            tool('session_close')
    return results


def check_baseline(binary, live):
    client = McpClient([str(binary), 'mcp'])
    try:
        client.initialize()
        runs = [('load', {'html': DENSE}, 'fixture')]
        if live:
            runs.extend(('navigate', {'url': url}, url) for url in [MDN_ELEMENTS, MDN_HTML])
        results = []
        for name, params, label in runs:
            tool = session_tools(client, scripting_enabled=False)
            try:
                tool(name, **params)
            except McpToolError as error:
                assert 'snapshot element limit exceeded' in str(error), error
                results.append({'case': label, 'reproduced': True,
                                'error': 'snapshot element limit exceeded'})
            else:
                raise AssertionError(f'Expected baseline snapshot failure on {label}')
            finally:
                tool('session_close')
        return results
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', nargs='?', default='target/release/rook')
    parser.add_argument('--baseline')
    parser.add_argument('--live', action='store_true')
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    rook = Path(args.rook).resolve()
    baseline = Path(args.baseline).resolve() if args.baseline else None
    inputs = [Path(__file__).resolve(), ROOT / 'scripts/mcp_client.py', rook, rook.with_name('rook-worker')]
    if baseline:
        inputs.extend([baseline, baseline.with_name('rook-worker')])

    def pins():
        return {str(p.relative_to(ROOT) if p.is_relative_to(ROOT) else p): hashlib.sha256(p.read_bytes()).hexdigest()
                for p in inputs}

    before = pins()
    client = McpClient([str(rook), 'mcp'])
    try:
        schemas = {tool['name']: tool['inputSchema'] for tool in client.initialize()['tools']}
        assert schemas['rook_snapshot']['properties']['cursor']['type'] == ['string', 'null']
        assert schemas['rook_snapshot']['required'] == ['session']
        for tool in ('rook_navigate', 'rook_evaluate'):
            option = schemas[tool]['properties']['capture_snapshot']
            assert option['type'] == 'boolean' and option['default'] is True
            assert 'capture_snapshot' not in schemas[tool]['required']
        fixture = check_fixture(client)
        live = check_live(client) if args.live else []
    finally:
        client.close()
    old = check_baseline(baseline, args.live) if baseline else []
    assert pins() == before
    report = {'generated_utc': datetime.now(timezone.utc).isoformat(),
              'scope': 'Native MCP snapshot fixture and optional public MDN GET-only smoke with scripting disabled',
              'input_sha256': before, 'inputs_unchanged': True, 'clean_exit': True,
              'fixture': fixture, 'live': live, 'baseline_failures': old}
    Path(args.output).write_text(json.dumps(report, indent=2) + '\n')
    print('Snapshot paging fixture passed, public MDN pages:', len(live))


if __name__ == '__main__':
    main()
