#!/usr/bin/env python3
"""Fresh actual HTTP dataset property/lifecycle contracts in three engines."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.dont_write_bytecode = True
from reference_browser import ReferenceBrowser
from reference_inputs import inputs, require

ROOT = Path(__file__).resolve().parents[1]
BODY = b'<!doctype html><title>Dataset</title><p id=status>Owned dataset reference</p>'
PREFIX = '''const encode=JSON.stringify,err=fn=>{try{fn();return 'no error';}catch(e){return e.name;}};
const e=document.createElement('div'),d=e.dataset;'''


def main():
    p = argparse.ArgumentParser()
    p.add_argument('rook')
    p.add_argument('--engine', choices=['all','rook','chrome','firefox'], default='all')
    p.add_argument('--output', default='reports/latest/dataset-correctness.json')
    args = p.parse_args()
    binary = Path(args.rook).resolve()
    cases = json.loads((ROOT/'benchmarks/dataset.json').read_text())['cases']
    before = inputs(binary)
    rows, cleanup, requests = [], [], []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            requests.append(dict(path=self.path, user_agent=self.headers.get('User-Agent')))
            self.send_response(200)
            self.send_header('Content-Type', 'text/html; charset=utf-8')
            self.send_header('Content-Length', str(len(BODY)))
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            self.wfile.write(BODY)

    server = ThreadingHTTPServer(('127.0.0.1',0), Handler)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    origin = 'http://127.0.0.1:'+str(server.server_port)
    try:
        for engine in (['rook','chrome','firefox'] if args.engine=='all' else [args.engine]):
            for case in cases:
                expected = case.get('engine_expected',{}).get(engine,case['expected'])
                row = dict(engine=engine, name=case['name'], expected=expected, standard_expected=case['expected'],
                           declared_reference_difference=case.get('reference_note'), correct=False)
                browser = None
                try:
                    browser = ReferenceBrowser(engine,binary,origin)
                    browser.navigate(origin+'/dataset')
                    source = '(()=>{'+PREFIX+'const value=(()=>{'+case['source']+'})();return encode(value);})()'
                    actual = json.loads(browser.evaluate(source))
                    row.update(actual=actual,correct=actual==expected,matches_standard_expected=actual==case['expected'])
                except Exception as error:
                    row['error'] = repr(error)
                finally:
                    if browser is not None:
                        try:
                            cleanup.append(dict(engine=engine,name=case['name'],**browser.close()))
                        except Exception as error:
                            cleanup.append(dict(engine=engine,name=case['name'],clean_exit=False,error=repr(error)))
                rows.append(row)
                print(engine,case['name'],row['correct'],flush=True)
                if not row['correct']:
                    print(json.dumps(row),flush=True)
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
    unchanged = inputs(binary)==before
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Fresh actual HTTP native dataset/DOMStringMap property, descriptor, namespace, coercion, receiver, prototype and selector/style cases. Existing UTF16 attribute difference explicitly retained. No full WebIDL/DOM/custom-elements/WPT or performance/security parity claim.',
                  **before,inputs_unchanged=unchanged,fixture_bytes=len(BODY),
                  fixture_sha256=hashlib.sha256(BODY).hexdigest(),results=rows,cleanup=cleanup,HTTP_requests=requests)
    out = ROOT/args.output
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(report,indent=2)+'\n')
    require(unchanged,'Dataset reference source drift')
    require(all(x['correct'] for x in rows),'Dataset reference mismatch; complete evidence retained')
    require(len(cleanup)==len(rows) and all(x['clean_exit'] and x.get('profile_removed',True) for x in cleanup),'Dataset browser/profile cleanup failed')
    print(dict(cases=len(rows),clean_profiles=len(cleanup)),flush=True)


if __name__ == '__main__':
    main()
