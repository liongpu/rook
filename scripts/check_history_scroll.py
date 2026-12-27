#!/usr/bin/env python3
"""Verify native camera restoration during AI document history traversal."""

import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
from http.server import BaseHTTPRequestHandler
import json
from pathlib import Path
import sys
import threading
import time

sys.dont_write_bytecode = True

from check_document_history import DEFINING
from check_session_open import MDN, ref, require, server
from mcp_client import McpClient, McpToolError
from png_capture import capture_png, decode_png

ROOT = Path(__file__).resolve().parents[1]


def pixel(metadata, data, x, y):
    image = decode_png(data, metadata, reconstruct=True)
    offset = (y*image['width']+x)*4
    return list(image['rgba'][offset:offset+4])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--live', action='store_true')
    parser.add_argument('--references', action='store_true')
    args = parser.parse_args()
    binary = args.rook.resolve()
    sources = [Path(__file__), binary, binary.with_name('rook-worker')]
    sources += [ROOT/name for name in ('scripts/check_document_history.py','scripts/check_session_open.py',
        'scripts/reference_browser.py','scripts/mcp_client.py','scripts/png_capture.py',
        'crates/rook-protocol/src/lib.rs','crates/rook-worker/src/main.rs','crates/rook-cli/src/agent.rs',
        'crates/rook-cli/src/navigation_history.rs','crates/rook-runtime/src/lib.rs','crates/rook-runtime/src/scroll.rs')]

    def pins():
        return {str(path):sha256(path.read_bytes()).hexdigest() for path in sources}

    before = pins()
    rows, hits, references = [], [], []
    idle = threading.Event()
    settings = dict(manual=True, shrink=False, redirect=False, load_scroll=False)

    def check(name, actual, expected):
        require(actual == expected, (name, actual, expected))
        rows.append(dict(name=name,correct=True,actual=actual,expected=expected))

    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*_):
            pass

        def reply(self, body, mime='text/html; charset=utf-8', status=200, headers=()):
            self.send_response(status)
            self.send_header('Content-Type',mime)
            self.send_header('Content-Length',str(len(body)))
            self.send_header('Cache-Control','no-store')
            for name,value in headers:
                self.send_header(name,value)
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = self.path
            hits.append(path)
            if path == '/idle-ready':
                idle.set()
                self.reply(b'OK','text/plain')
                return
            if path == '/late.css':
                time.sleep(.04)
                self.reply(b'#lower{height:1900px}', 'text/css')
                return
            if path == '/redirect' and settings['redirect']:
                self.reply(b'',status=302,headers=(('Location','/different'),))
                return
            title = path.removeprefix('/')
            height = 290 if path=='/shrink' and settings['shrink'] else 1900
            css = 'html,body{margin:0}#top,#lower{width:2200px}#top{height:480px;background-color:#e62832}'
            css += '#lower{background-color:#2654cd}'
            css += '' if path=='/async' else f'#lower{{height:{height}px}}'
            html = f'<!doctype html><title>{title}</title><style>{css}</style>'
            if path == '/async':
                html += '<link rel="stylesheet" href="/late.css">'
            if path == '/a':
                html += '<script>globalThis.nativeScroll=window.scrollTo.bind(window);window.scrollTo=()=>{throw Error("override")}</script>'
            if path == '/manual' and settings['manual']:
                html += '<script>history.scrollRestoration="manual"</script>'
            if path == '/zero' and settings['load_scroll']:
                html += '<script>addEventListener("load",()=>scrollTo(0,90))</script>'
            html += '<a id="next" href="/b">Next</a><div id="top"></div><div id="lower"></div>'
            self.reply(html.encode())

    def tool(name, **params):
        return json.loads(client.tool('rook_'+name,params))

    def evaluate(session, source):
        return json.loads(tool('evaluate',session=session,source=f'JSON.stringify({source})',capture_snapshot=False)['page']['result'])

    def position(session):
        return evaluate(session,'[scrollX,scrollY]')

    def travel(session, delta):
        return tool('history',session=session,delta=delta,capture_snapshot=False)

    def reject(name, term, **params):
        try:
            tool(name,**params)
        except McpToolError as error:
            require(term in str(error),str(error))
            return True
        raise RuntimeError((name,'unexpected success'))

    with ExitStack() as stack:
        origin=stack.enter_context(server(Handler))
        client=McpClient([binary,'mcp','--allow-loopback-origin',origin])
        stack.callback(client.close)
        client.initialize()

        def open_page(session, path):
            return tool('navigate',session=session,url=origin+path,capture_snapshot=False)

        session=tool('session_create',url=origin+'/a')['session']
        tool('set_viewport',session=session,width=480,height=320)
        tool('scroll',session=session,x=11,y=400)
        old_meta, old_png = capture_png(tool,session)
        check('initial root camera paints red section',pixel(old_meta,old_png,25,20),[230,40,50,255])
        rendered = tool('evaluate',session=session,
                        source="setTimeout(async()=>{await nativeScroll(52,560); await fetch('/idle-ready')},100);")
        require(idle.wait(4),'Idle native scroll did not issue its fixture request')
        target=tool('click',session=session,ref=ref(rendered,'next'))
        check('native link departs after an idle scroll with no intervening API read',target['page']['url'],origin+'/b')
        tool('scroll',session=session,x=28,y=310)
        back=travel(session,-1)
        check('Back restores both axes after idle JS scrolling and page function overrides',
              [position(session),back['page']['url'],'snapshot' in back['page'],'saved_history_scroll' in back['page']],
              [[52,560],origin+'/a',False,False])
        check('restored camera revokes the old PNG frame',reject('read_png','stale',session=session,frame=old_meta['frame'],offset=0,length=16),True)
        fresh_meta, fresh_png = capture_png(tool,session)
        check('fresh PNG paints the restored blue section',pixel(fresh_meta,fresh_png,25,20),[38,84,205,255])
        travel(session,1)
        check('Forward restores the other document offset',position(session),[28,310])

        other=tool('session_create',url=origin+'/a')['session']
        tool('navigate',session=other,url=origin+'/b')
        travel(other,-1)
        check('the same URL in another session has its own root camera',position(other),[0,0])
        tool('session_close',session=other)

        open_page(session,'/manual')
        tool('scroll',session=session,x=12,y=350)
        open_page(session,'/c')
        settings['manual']=False
        travel(session,-1)
        check('old page in manual mode does not leave a saved offset',position(session),[0,0])
        tool('scroll',session=session,x=15,y=470)
        open_page(session,'/c')
        settings['manual']=True
        travel(session,-1)
        check('new page in manual mode declines a previously saved offset',position(session),[0,0])

        open_page(session,'/zero')
        check('initial automatic origin is zero',position(session),[0,0])
        open_page(session,'/c')
        settings['load_scroll']=True
        travel(session,-1)
        check('saved zero overrides the new page load scroll',position(session),[0,0])

        open_page(session,'/shrink')
        tool('scroll',session=session,x=0,y=1550)
        open_page(session,'/c')
        settings['shrink']=True
        travel(session,-1)
        clamped=evaluate(session,'[scrollY,document.documentElement.scrollHeight-innerHeight]')
        check('shorter destination clamps to its current reachable edge',clamped[0]==clamped[1] and 0<clamped[0]<1550,True)

        open_page(session,'/redirect')
        tool('scroll',session=session,x=19,y=420)
        open_page(session,'/c')
        settings['redirect']=True
        redirected=travel(session,-1)
        check('changed redirect starts the destination at its own camera',[redirected['page']['url'],position(session)],
              [origin+'/different',[0,0]])

        open_page(session,'/async')
        tool('scroll',session=session,x=17,y=1100)
        open_page(session,'/c')
        index=len(hits)
        travel(session,-1)
        check('restore waits for a freshly downloaded stylesheet',
              [position(session),hits[index:]],[[17,1100],['/async','/late.css']])
        check('the public history tool rejects a supplied camera payload',
              reject('history','unknown field',session=session,delta=1,offset={'x':2,'y':90}),True)
        tool('session_close',session=session)

        if args.references:
            from reference_browser import ReferenceBrowser

            for engine in ('rook','chrome','firefox'):
                browser=ReferenceBrowser(engine,binary,origin,capture_snapshot=False)
                actual=[]
                try:
                    for path,y in (('/ref-a',410),('/ref-b',275)):
                        browser.navigate(origin+path)
                        browser.evaluate(f'window.scrollTo(0,{y}); 0')
                        actual_y = browser.evaluate('scrollY')
                        require(float(actual_y)==y,(engine,path,'initial position',actual_y))
                    for delta, path, height in ((-1,'/ref-a',410),(1,'/ref-b',275)):
                        if engine=='rook':
                            browser.rook_page_call('rook_history',delta=delta)
                        elif engine=='firefox':
                            browser.client.call('browsingContext.traverseHistory',dict(context=browser.client.context,delta=delta))
                        else:
                            history=browser.client.call('Page.getNavigationHistory',session=browser.session)
                            entry=history['entries'][history['currentIndex']+delta]['id']
                            browser.client.call('Page.navigateToHistoryEntry',dict(entryId=entry),browser.session)
                        deadline=time.monotonic()+7
                        while True:
                            result=json.loads(browser.evaluate('JSON.stringify([location.pathname,scrollY])'))
                            if result==[path,height]:
                                break
                            require(time.monotonic()<deadline,(engine,result,[path,height]))
                            time.sleep(.005)
                        actual.append(result)
                finally:
                    cleanup=browser.close()
                    require(cleanup['clean_exit'] and cleanup.get('profile_removed',True),cleanup)
                check(engine+' native document scrolling through Back and Forward',actual,[['/ref-a',410],['/ref-b',275]])
                references.append(dict(engine=engine,version=browser.metadata,cleanup=cleanup,actual=actual))

    public = None
    if args.live:
        with ExitStack() as stack:
            client=McpClient([binary,'mcp'])
            stack.callback(client.close)
            client.initialize()
            session=tool('session_create',url=MDN,capture_snapshot=False)['session']
            scroll=tool('scroll',session=session,x=0,y=420)
            y=json.loads(scroll['page']['result'])['top']
            require(y==420,('public fixture was not scrollable',y))
            tool('navigate',session=session,url=DEFINING,capture_snapshot=False)
            restored=travel(session,-1)
            check('public HTTPS MDN Back restores the native root camera',
                  [restored['page']['url'],position(session)],[MDN,[0,420]])
            public=dict(url=MDN,via=DEFINING,restored_scroll_y=y)
            tool('session_close',session=session)

    require(pins()==before,'Scroll history inputs changed')
    report=dict(generated_utc=datetime.now(timezone.utc).isoformat(),input_sha256=before,inputs_unchanged=True,
                results=rows,references=references,public=public,http_requests=hits)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(f'{len(rows)} history scroll checks passed')


if __name__=='__main__':
    main()
