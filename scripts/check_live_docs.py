#!/usr/bin/env python3
"""Opt-in public GET-only document corpus; content access, not full compatibility."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import sys
from urllib.parse import urljoin, urlsplit

sys.dont_write_bytecode = True
from mcp_client import McpClient

ROOT = Path(__file__).resolve().parents[1]
# A live navigation can use both the 10-second document fetch and the
# 12-second document loading phase. Let MCP return the actual browser result.
NAVIGATION_REPLY_TIMEOUT_SECONDS = 30
SITES = [
    ('https://www.rust-lang.org/learn', 'Learn Rust', 'Rust'),
    ('https://docs.python.org/3/tutorial/', 'The Python Tutorial', 'Python'),
    ('https://www.gnu.org/licenses/gpl-3.0.html', 'GNU General Public License', 'GNU GENERAL PUBLIC LICENSE'),
]
SOURCE = '''JSON.stringify({title:document.title,links:document.querySelectorAll('a').length,
text:document.body.textContent.slice(0,16000),textLength:document.body.textContent.length,
contentRoot:document.documentElement.dataset.content_root??null,
connectedNodes:(()=>{let n=0,q=[document];while(q.length){const e=q.pop();n++;for(const c of e.childNodes)q.push(c);}return n;})()})'''


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('rook',nargs='?',default=str(ROOT/'target/release/rook'))
    parser.add_argument('--output',default='reports/latest/live-docs.json')
    args = parser.parse_args()
    binary = Path(args.rook).resolve()
    paths = [Path(__file__), ROOT/'scripts/mcp_client.py', binary, binary.parent/'rook-worker']
    pins = lambda: {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before = pins()
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Public GET-only Rust/Python/GNU reading and Python tutorial link click through native MCP. Remote content is mutable and not pinned; Text prefix hashes cover at most16000 UTF16 units of observed decoded output, not full documents or raw HTTP body hashes. Warnings retained; no script/layout/paint, whole-page parity or performance claim.',
                  input_sha256=before, navigation_reply_timeout_seconds=NAVIGATION_REPLY_TIMEOUT_SECONDS,
                  results=[], fatal_error=None, ok=False)
    client = McpClient([str(binary), 'mcp'])

    def tool(name, **kw):
        timeout = NAVIGATION_REPLY_TIMEOUT_SECONDS if name in ('navigate', 'click') else 15
        return json.loads(client.tool('rook_'+name, kw, timeout=timeout))

    def observe(page, session):
        value = json.loads(tool('evaluate', session=session, source=SOURCE)['page']['result'])
        return dict(url=page['url'], http_status=page['http_status'],
                    document_complete=page['document_complete'], realm_valid=page['realm_valid'],
                    title=value['title'], links=value['links'], content_root=value['contentRoot'], connected_nodes=value['connectedNodes'], text_utf16_units=value['textLength'], text_prefix_utf16_bound=16000,
                    text_prefix_sha256=hashlib.sha256(value['text'].encode()).hexdigest(),
                    warnings=page['warnings']), value

    try:
        client.initialize()
        for url, title_part, text_part in SITES:
            sid = tool('session_create')['session']
            r = tool('navigate', session=sid, url=url)
            row, value = observe(r['page'], sid)
            row['requested_url'] = url
            row['correct'] = (row['http_status'] == 200 and row['document_complete'] and row['realm_valid']
                              and title_part in value['title'] and text_part in value['text'] and value['links'] > 0)
            report['results'].append(row)
            if not row['correct']:
                raise RuntimeError('Live document read mismatch: '+url)
            if 'docs.python.org' in url:
                snap = tool('snapshot', session=sid)['page']['snapshot']
                link = next(n for n in snap['nodes'] if n['tag'] == 'a' and n['attributes'].get('href') == 'introduction.html')
                destination = urljoin(row['url'], link['attributes']['href'])
                if urlsplit(destination).netloc != urlsplit(row['url']).netloc:
                    raise RuntimeError('Tutorial click must remain same origin')
                followed = tool('click', session=sid, ref=link['ref'])
                clicked, content = observe(followed['page'], sid)
                clicked['correct'] = (clicked['url'] == destination and clicked['http_status'] == 200
                                      and clicked['document_complete'] and clicked['realm_valid']
                                      and 'Introduction' in content['title'] and 'Python' in content['text'])
                clicked['requested_action'] = 'native snapshot ref click on introduction.html'
                clicked['dataset_correct'] = content['contentRoot']=='../' and not any('content_root' in str(w) for w in clicked['warnings'])
                clicked['correct'] = clicked['correct'] and clicked['dataset_correct']
                report['results'].append(clicked)
                if not clicked['correct']:
                    raise RuntimeError('Live tutorial click mismatch')
            print(row['url'], 'read correctly; warnings', len(row['warnings']), flush=True)
            tool('session_close', session=sid)
        report['ok'] = len(report['results']) == 4
    except Exception as error:
        report['fatal_error'] = str(error)
        raise
    finally:
        try:
            client.close()
            report['clean_exit'] = True
        finally:
            report['inputs_unchanged'] = before == pins()
            (ROOT/args.output).write_text(json.dumps(report, indent=2)+'\n')
    if not report['ok'] or not report['inputs_unchanged']:
        raise RuntimeError('Live docs incomplete or input drift')


if __name__ == '__main__':
    main()
