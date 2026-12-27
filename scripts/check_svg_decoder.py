#!/usr/bin/env python3
"""Bounded decode + passive SVG validation, with actual current native vector input."""
import base64,datetime,gzip,hashlib,json,struct,sys,zlib
from pathlib import Path
sys.dont_write_bytecode=True
from svg_preview import decode_preview,MAX_BYTES
ROOT=Path(__file__).resolve().parents[1]
def main():
    rows=[];paths=[Path(__file__),ROOT/'scripts/svg_preview.py',ROOT/'reports/latest/preview.svg'];before={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    def pack(svg):
        raw=svg.encode();return dict(mime='image/svg+xml',encoding='gzip+base64',revision=1,viewport={'width':10,'height':10},uncompressed_bytes=len(raw),data=base64.b64encode(gzip.compress(raw,mtime=0)).decode())
    prefix='<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10">';suffix='</svg>'
    def check(name,fn,accept=False):
        ok=False;error=''
        try:fn();ok=accept
        except Exception as e:error=str(e);ok=not accept
        rows.append(dict(name=name,correct=ok,error=error));assert ok,rows[-1]
    good=pack(prefix+'<defs><path id="g0x1" d="M0 0L1 1Z"/></defs><g fill="rgb(0, 0, 0)" transform="translate(0 0) scale(1 -1)"><use href="#g0x1" x="0" y="0"/></g>'+suffix)
    check('valid-passive-outline-profile',lambda:decode_preview(json.dumps(good),1,{'width':10,'height':10}),True)
    actual=(ROOT/'reports/latest/preview.svg').read_text();native=pack(actual);native['viewport']={'width':1280,'height':720};check('actual-native-export-decodes-and-validates',lambda:decode_preview(json.dumps(native),1,{'width':1280,'height':720}),True)
    def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
    def png(width=2,height=2,raw=None,extra=b'',color=6):
        return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',width,height,8,color,0,0,0))+extra+chunk(b'IDAT',zlib.compress(raw if raw is not None else (b'\0'+b'\xff'*8)*2))+chunk(b'IEND',b'')
    def image(data,prefix='data:image/png;base64,'):
        return '<image x="0" y="0" width="2" height="2" preserveAspectRatio="none" href="'+prefix+base64.b64encode(data).decode()+'"/>'
    check('normalized-native-RGBA8-PNG-raster',lambda:decode_preview(json.dumps(pack(prefix+image(png())+suffix))),True)
    for name,data in [('CRC',png()[:-1]+b'!'),('truncated',png()[:-12]),('trailing',png()+b'owned'),('expanded',png(raw=b'x'*100)),('short-pixels',png(raw=b'')),('row-filter',png(raw=(b'\x05'+b'\xff'*8)*2)),('oversize',png(width=4097)),('pixel-budget',png(width=4096,height=4096)),('color-profile',png(extra=chunk(b'iCCP',b'owned'))),('not-RGBA8',png(color=2)),('nested-zlib',png(raw=(b'\0'+b'\xff'*8)*2)+b'')]:
        if name=='nested-zlib':data=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',2,2,8,6,0,0,0))+chunk(b'IDAT',zlib.compress((b'\0'+b'\xff'*8)*2)+zlib.compress(b'owned'))+chunk(b'IEND',b'')
        check('embedded-PNG-'+name,lambda data=data:decode_preview(json.dumps(pack(prefix+image(data)+suffix))))
    check('embedded-SVG-data-URI-rejected',lambda:decode_preview(json.dumps(pack(prefix+image(b'<svg/>','data:image/svg+xml;base64,')+suffix))))
    for name,body in [('script','<script>alert(1)</script>'),('foreignObject','<foreignObject/>'),('image-external','<image href="https://example.invalid/a"/>'),('animate','<animate attributeName="x"/>'),('external-use','<use href="https://example.invalid/a"/>'),('file-use','<use href="file:///private/owned"/>'),('event-attribute','<g onload="alert(1)"/>'),('paint-URL','<rect fill="url(https://example.invalid/a)"/>'),('unknown-namespace','<x xmlns="urn:owned"/>'),('duplicate-glyph-id','<path id="g0x1" d="Z"/><path id="g0x1" d="Z"/>'),('missing-definition','<use href="#g0x3"/>'),('huge-number','<rect x="1e400"/>'),('path-byte-budget','<path d="'+('L0 0'*5000)+'"/>'),('literal-text','Page text'),('doctype','<!DOCTYPE svg><path/>'),('entity','<!ENTITY x "owned">')]:
        d=pack(prefix+body+suffix);check(name,lambda d=d:decode_preview(json.dumps(d)))
    for name,change in [('wrong-MIME',{'mime':'text/html'}),('unknown-field',{'owned':'injected'}),('expanded-budget',{'uncompressed_bytes':MAX_BYTES+1}),('invalid-base64',{'data':'!bad!'}),('compressed-budget',{'data':base64.b64encode(bytes(44*1024+1)).decode()}),('boolean-viewport',{'viewport':{'width':True,'height':10}})]:
        d={**good,**change};check(name,lambda d=d:decode_preview(json.dumps(d)))
    bomb=pack('x'*(MAX_BYTES+1));bomb['uncompressed_bytes']=MAX_BYTES;check('gzip-expansion-read-is-bounded',lambda:decode_preview(json.dumps(bomb)))
    check('wire-byte-budget',lambda:decode_preview('x'*(64*1024+1)))
    check('stale-revision',lambda:decode_preview(json.dumps(good),2))
    check('stale-viewport',lambda:decode_preview(json.dumps(good),1,{'width':11,'height':10}))
    d=pack(prefix.replace('width="10"','width="4096"').replace('height="10"','height="4096"').replace('0 0 10 10','0 0 4096 4096')+suffix);d['viewport']={'width':4096,'height':4096};check('viewport-pixel-budget',lambda:decode_preview(json.dumps(d)))
    assert before=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    (ROOT/'reports/latest/svg-decoder-checks.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual native export and owned malformed/active/external/expanded/stale SVG inputs, not parser/rasterizer security audit',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
