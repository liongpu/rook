#!/usr/bin/env python3
"""Opt-in public GET-only navigation/Fetch and virtual CSS viewport smoke, not broad compatibility/performance."""
import datetime
import hashlib
import json
from pathlib import Path
import select
import subprocess
import sys
import time

binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()
paths=[Path(__file__).resolve(),binary,binary.parent/'rook-worker'];before={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
process=subprocess.Popen([str(binary),'agent'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
report={'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'scope':'Hacker News navigation plus Example Domain same-origin HTTPS fetch through persistent AI API; no compatibility or performance superiority claim','steps':[],'input_sha256':before}
sequence=0


def call(method,**params):
    global sequence
    sequence+=1;started=time.monotonic()
    process.stdin.write((json.dumps({'id':sequence,'method':method,'params':params})+'\n').encode());process.stdin.flush()
    if not select.select([process.stdout],[],[],55)[0]:raise RuntimeError('API response timeout')
    response=json.loads(process.stdout.readline(512*1024))
    if not response['ok']:raise RuntimeError(response)
    result=response['result']
    if 'page' in result:
        page=result['page'];report['steps'].append({'method':method,'url':page.get('url'),'http_status':page.get('http_status'),'title':page.get('snapshot',{}).get('title'),'elapsed_ms':(time.monotonic()-started)*1000,'warnings':page.get('warnings',[]),'navigations':result.get('navigations',[])})
    return result


try:
    session=call('session.create')['session']
    loaded=call('navigate',session=session,url='https://news.ycombinator.com/')
    assert loaded['page']['http_status']==200 and loaded['page']['snapshot']['title']=='Hacker News'
    link=next(node['ref'] for node in loaded['page']['snapshot']['nodes'] if node['attributes'].get('href')=='newest')
    followed=call('click',session=session,ref=link)
    assert followed['page']['http_status']==200 and followed['page']['url']=='https://news.ycombinator.com/newest'
    result=call('evaluate',session=session,source='JSON.stringify({title:document.title,links:document.querySelectorAll("a").length})')
    extracted=json.loads(result['page']['result']);assert extracted['links']>0 and 'Hacker News' in extracted['title']
    report['extracted']=extracted
    example=call('navigate',session=session,url='https://example.com/')
    assert example['page']['http_status']==200
    call('evaluate',session=session,source="fetch('/').then(async response=>{globalThis.liveFetch={status:response.status,type:response.type,containsExample:(await response.text()).includes('Example Domain')};document.body.setAttribute('data-fetch-complete','1')}).catch(error=>{globalThis.liveFetch={error:String(error)};document.body.setAttribute('data-fetch-complete','1')})")
    waited=call('wait',session=session,selector='[data-fetch-complete]',timeout_ms=2000)
    assert waited['condition_met'],waited
    result=call('evaluate',session=session,source='JSON.stringify(liveFetch)')
    report['live_fetch']=json.loads(result['page']['result'])
    assert report['live_fetch']=={'status':200,'type':'basic','containsExample':True},report['live_fetch']
    source='JSON.stringify({width:innerWidth,height:innerHeight,padding:getComputedStyle(document.body).paddingTop,source:document.querySelector("style").textContent})'
    before_css=json.loads(call('evaluate',session=session,source=source)['page']['result'])
    assert 'padding:25vh' in before_css['source'],before_css
    assert [before_css['width'],before_css['height'],before_css['padding']]==[1280,720,'180px'],before_css
    call('set_viewport',session=session,width=1280,height=900)
    after_css=json.loads(call('evaluate',session=session,source=source)['page']['result'])
    assert [after_css['width'],after_css['height'],after_css['padding']]==[1280,900,'225px'],after_css
    report['live_viewport_css']={'before':before_css,'after':after_css,'scope':'actual Example Domain 25vh body padding responds to trusted AI viewport; font metadata supported; color-scheme/layout/render still unsupported, no whole-page CSS parity'}
    font_source='JSON.stringify({size:getComputedStyle(document.body).fontSize,line:getComputedStyle(document.body).lineHeight,family:getComputedStyle(document.body).fontFamily,weight:getComputedStyle(document.body).fontWeight})'
    live_font=json.loads(call('evaluate',session=session,source=font_source)['page']['result'])
    assert live_font=={'size':'16px','line':'25.6px','family':'system-ui, sans-serif','weight':'400'},live_font
    report['live_font_css']={'actual':live_font,'scope':'actual Example Domain font shorthand computed metadata; no font loading/shaping/layout/paint proof'}
    metrics_source='JSON.stringify((()=>{const canvas=document.createElement("canvas"),context=canvas.getContext("2d");context.font=getComputedStyle(document.body).font;context.fontKerning="normal";const text=document.querySelector("p").textContent,m=context.measureText(text);return {text,font:context.font,width:m.width,ascent:m.actualBoundingBoxAscent,descent:m.actualBoundingBoxDescent};})())'
    live_metrics=json.loads(call('evaluate',session=session,source=metrics_source)['page']['result'])
    assert 'This domain is for use in documentation examples' in live_metrics['text'] and live_metrics['width']>0 and live_metrics['ascent']>0,live_metrics
    report['live_text_metrics']={'actual':live_metrics,'scope':'actual HTTPS page paragraph measured with bundled Noto fallback through Rust Canvas2D; no site font download/Chrome geometry or pixel parity/performance claim'}

    call('evaluate',session=session,source='document.cookie="rook_owned_probe=HTTPS-cookie; Secure; SameSite=Strict; Path=/";localStorage.setItem("rook_owned_probe","HTTPS-local");sessionStorage.setItem("rook_owned_probe","HTTPS-session")')
    call('navigate',session=session,url='https://example.com/')
    live_storage=json.loads(call('evaluate',session=session,source='JSON.stringify([localStorage.getItem("rook_owned_probe"),sessionStorage.getItem("rook_owned_probe")])')['page']['result'])
    assert live_storage==['HTTPS-local','HTTPS-session'],live_storage
    report['live_storage']={'actual':live_storage,'scope':'broker-granted public HTTPS document, both ephemeral session-private areas survive same-origin navigation; no durable profile/shared windows or broad site compatibility claim'}
    live_cookie=call('evaluate',session=session,source='document.cookie.split("; ").includes("rook_owned_probe=HTTPS-cookie")')['page']['result']
    assert live_cookie=='true',live_cookie
    report['live_cookie']={'actual':True,'scope':'session-private Secure/SameSite Strict script cookie survives real HTTPS same-origin navigation on Example Domain; no authentication/public mutation or broad compatibility claim'}
    report['ok']=True
    call('session.close',session=session)
except Exception as error:
    report['ok']=False;report['error']=str(error)
finally:
    process.stdin.close()
    try:process.wait(timeout=5)
    except subprocess.TimeoutExpired:process.kill();process.wait()
    report['inputs_unchanged']=before=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};assert report['inputs_unchanged']
    path=Path('reports/latest/live-smoke.json');path.parent.mkdir(parents=True,exist_ok=True);path.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
print(json.dumps(report,ensure_ascii=False,indent=2))
if not report['ok']:raise SystemExit(1)
