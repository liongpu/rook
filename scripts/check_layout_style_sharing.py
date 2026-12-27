#!/usr/bin/env python3
"""Render and activate a visible row in a document with repeated computed styles."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from mcp_client import McpClient, McpToolError
from png_capture import capture_png, decode_png

ROWS = 1800
OVER_BUDGET_ROWS = 2400
BLUE = [24, 83, 127, 255]
GREEN = [14, 115, 65, 255]
WHITE = [255, 255, 255, 255]
MDN = 'https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements'


def pixels(image, points):
    colors = []
    for x, y in points:
        offset = (y * image['width'] + x) * 4
        colors.append(list(image['rgba'][offset:offset + 4]))
    return colors


def make_client(binary):
    client = McpClient([str(binary), 'mcp'])

    def tool(name, session=None, **params):
        if session is not None:
            params['session'] = session
        return json.loads(client.tool('rook_' + name, params))

    return client, tool


def fixture(binary, expect_original_budget):
    body = ''.join(f'<div id="row-{i}" class="row{" alternate" if i % 2 else ""}"></div>'
                   for i in range(ROWS))
    html = ('<!doctype html><style>body{margin:0;background-color:white}'
            '.row{height:2px;width:80px;background-color:rgb(24,83,127)}'
            '.alternate{width:120px;background-color:rgb(14,115,65)}</style>'
            + body + '<script>document.body.addEventListener("click", '
            'event=>{document.body.dataset.clicked=event.target.id})</script>')
    client, tool = make_client(binary)
    try:
        client.initialize()
        sid = tool('session_create')['session']
        loaded = tool('load', sid, html=html)['page']
        assert loaded['ok'] and loaded['document_complete']
        try:
            frame, data = capture_png(tool, sid)
        except McpToolError as error:
            if not expect_original_budget or 'layout style memory budget exceeded' not in str(error):
                raise
            assert tool('evaluate', sid, source='document.body.children.length',
                        capture_snapshot=False)['page']['result'] == str(ROWS + 1)
            return dict(rows=ROWS, original_budget_rejection=True)
        assert not expect_original_budget, 'The baseline unexpectedly rendered the stress fixture'
        render_ms = next(row['elapsed_ms'] for row in reversed(client.metrics)
                         if row['tool'] == 'rook_render_png')
        image = decode_png(data, frame, reconstruct=True)
        colors = pixels(image, [(10, 1), (100, 1), (10, 3), (100, 3)])
        assert colors == [BLUE, WHITE, GREEN, GREEN], colors
        geometry = tool('evaluate', sid, capture_snapshot=False, source=(
            'JSON.stringify((()=>{const r=document.getElementById("row-1799").getBoundingClientRect();'
            'return [r.x,r.y,r.width,r.height]})())'))
        coords = json.loads(geometry['page']['result'])
        assert coords == [0, 3598, 120, 2], coords
        assert tool('click_at', sid, frame=frame['frame'], x=100, y=3)['page']['ok']
        clicked = tool('evaluate', sid, source='document.body.dataset.clicked', capture_snapshot=False)['page']
        assert clicked['result'] == 'row-1', clicked
        return dict(rows=ROWS, pixels=colors, final_row=coords, native_click=clicked['result'],
                    render_rpc_ms=render_ms, png_sha256=hashlib.sha256(data).hexdigest())
    finally:
        client.close()


def distinct_styles(binary, rows, *, expect_rejection):
    html = '<!doctype html>' + ''.join(f'<div style="width:{i + 1}px;height:2px"></div>'
                                       for i in range(rows))
    client, tool = make_client(binary)
    try:
        client.initialize()
        sid = tool('session_create')['session']
        assert tool('load', sid, html=html)['page']['document_complete']
        try:
            frame, data = capture_png(tool, sid)
        except McpToolError as error:
            if not expect_rejection or 'layout style memory budget exceeded' not in str(error):
                raise
            retained = tool('evaluate', sid, source='document.body.children.length', capture_snapshot=False)
            assert retained['page']['result'] == str(rows)
            return dict(rows=rows, cap_enforced=True, realm_recovered=True)
        if expect_rejection:
            raise AssertionError('Expected the distinct styles to reach the layout style memory budget')
        decode_png(data, frame, reconstruct=True)
        geometry = tool('evaluate', sid, capture_snapshot=False, source=(
            'JSON.stringify((()=>{const b=document.body,r=b.lastElementChild.getBoundingClientRect();'
            'return [b.children.length,r.x,r.y,r.width,r.height]})())'))
        count, *coords = json.loads(geometry['page']['result'])
        assert count == rows and coords == [8, 8 + 2 * (rows - 1), rows, 2], (count, coords)
        return dict(rows=rows, final_row=coords, png_sha256=hashlib.sha256(data).hexdigest())
    finally:
        client.close()


def public_page(binary, output):
    client, tool = make_client(binary)
    outcome = dict(url=MDN, verified=False)
    try:
        client.initialize()
        sid = tool('session_create')['session']
        opened = tool('navigate', sid, url=MDN)['page']
        assert opened['http_status'] == 200 and opened['document_complete'], opened
        outcome.update(title=opened['snapshot']['title'], http_status=opened['http_status'])
        frame, data = capture_png(tool, sid)
        image = decode_png(data, frame, reconstruct=True)
        assert (image['width'], image['height']) == (1280, 720)
        png = output.with_suffix('.png')
        png.write_bytes(data)
        outcome.update(verified=True, png=str(png), png_sha256=hashlib.sha256(data).hexdigest(),
                       width=image['width'], height=image['height'],
                       render_rpc_ms=next(row['elapsed_ms'] for row in reversed(client.metrics)
                                          if row['tool'] == 'rook_render_png'))
    except (AssertionError, RuntimeError) as error:
        outcome['error'] = str(error)
    finally:
        client.close()
    return outcome


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--expect-original-budget', action='store_true')
    parser.add_argument('--live', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    evidence = dict(generated_utc=datetime.now(timezone.utc).isoformat(),
                    executables_sha256={name: hashlib.sha256(binary.with_name(name).read_bytes()).hexdigest()
                                        for name in ('rook', 'rook-worker')})
    try:
        evidence['fixture'] = fixture(binary, args.expect_original_budget)
        if not args.expect_original_budget:
            evidence['distinct_styles'] = distinct_styles(binary, ROWS, expect_rejection=False)
            evidence['distinct_style_budget'] = distinct_styles(
                binary, OVER_BUDGET_ROWS, expect_rejection=True)
    finally:
        if args.live:
            evidence['live'] = public_page(binary, args.output)
        args.output.write_text(json.dumps(evidence, indent=2) + '\n')
    if args.live and not evidence['live']['verified']:
        raise SystemExit('Public MDN screenshot failed; see retained report')
    print('Verified layout style sharing fixture and recorded requested public evidence.')


if __name__ == '__main__':
    main()
