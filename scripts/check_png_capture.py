#!/usr/bin/env python3
"""Actual native PNG plus owned malformed codec/metadata/chunk peers, not an audit."""
import base64,datetime,hashlib,json,struct,sys,zlib
from pathlib import Path
sys.dont_write_bytecode=True
from png_capture import capture_png,decode_png,MAX_BYTES
ROOT=Path(__file__).resolve().parents[1]
def main():
    rows=[];paths=[Path(__file__),ROOT/'scripts/png_capture.py',ROOT/'reports/latest/native-preview.png'];pins=lambda:{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths};before=pins()
    def check(name,fn,accept=False):
        ok=False;error=''
        try:fn();ok=accept
        except Exception as e:error=str(e);ok=not accept
        rows.append(dict(name=name,correct=ok,error=error));assert ok,rows[-1]
    def chunk(k,p):return struct.pack('>I',len(p))+k+p+struct.pack('>I',zlib.crc32(p,zlib.crc32(k))&0xffffffff)
    def png(w=2,h=2,raw=None,extra=b'',color=6):return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,color,0,0,0))+extra+chunk(b'IDAT',zlib.compress(raw if raw is not None else (b'\0'+b'\xff'*8)*2))+chunk(b'IEND',b'')
    good=png();check('valid-owned-RGBA8-PNG',lambda:decode_png(good),True);check('actual-native-frame-validates',lambda:decode_png((ROOT/'reports/latest/native-preview.png').read_bytes(),{'width':1280,'height':720}),True)
    for name,data in [('truncated',good[:-1]),('missing-end',good[:-12]),('trailing',good+b'owned'),('CRC',good[:-1]+b'!'),('XML',b'<svg onload="owned()"/>'),('wrong-color-format',png(color=2)),('inflation-too-long',png(raw=b'x'*100)),('inflation-too-short',png(raw=b'')),('filter',png(raw=(b'\x05'+b'\xff'*8)*2)),('viewport-dimension',png(w=16385,h=1)),('pixel-count',png(w=4096,h=4096)),('ICC-profile',png(extra=chunk(b'iCCP',b'owned'))),('animation',png(extra=chunk(b'acTL',b'owned'))),('byte-budget',bytes(MAX_BYTES+1))]:check('PNG-'+name,lambda data=data:decode_png(data))
    check('PNG-metadata-dimensions',lambda:decode_png(good,{'width':3,'height':2}))
    def fake(changes=None,meta_changes=None):
        meta={'mime':'image/png','frame':'owned-session:frame1','bytes':len(good),'width':2,'height':2,'revision':1,'chunk_bytes':32768};meta.update(meta_changes or {})
        def tool(name,**kw):
            if name=='render_png':return {'page':{'result':json.dumps(meta)}}
            c={'frame':meta['frame'],'mime':'image/png','encoding':'base64','offset':kw['offset'],'bytes':len(good),'total_bytes':meta['bytes'],'revision':meta['revision'],'width':meta['width'],'height':meta['height'],'data':base64.b64encode(good).decode()};c.update(changes or {});return {'page':{'result':json.dumps(c)}}
        return lambda:capture_png(tool,'owned-session')
    check('valid-owned-chunk-peer',fake(),True)
    for name,change in [('foreign-frame',{'frame':'other-session:frame1'}),('wrong-offset',{'offset':1}),('boolean-offset',{'offset':False}),('invalid-base64',{'data':'!'}),('wrong-count',{'bytes':1}),('wrong-total',{'total_bytes':1}),('wrong-revision',{'revision':2}),('wrong-width',{'width':3}),('wrong-MIME',{'mime':'text/html'}),('unknown-field',{'path':'file:///private/owned'})]:check('peer-'+name,fake(change))
    for name,change in [('byte-budget',{'bytes':MAX_BYTES+1}),('pixel-budget',{'width':4096,'height':4096}),('boolean-size',{'bytes':True}),('dimension-type',{'width':True}),('wrong-MIME',{'mime':'text/html'}),('chunk-budget',{'chunk_bytes':65536}),('unknown-field',{'path':'file:///private/owned'})]:check('metadata-'+name,fake(meta_changes=change))
    # Every prefix lacks exact PNG termination, independent of permissive image decoder behavior.
    for n in range(len(good)):check('bounded-truncated-prefix-'+str(n),lambda n=n:decode_png(good[:n]))
    assert pins()==before
    (ROOT/'reports/latest/png-capture-checks.json').write_text(json.dumps(dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),scope='actual native PNG and owned malformed normalized-PNG/metadata/chunk peers; complete stream/schema/pixel/CRC/size invariants, not sustained fuzz or an independent parser/OS decoder audit',input_sha256=before,inputs_unchanged=True,results=rows),indent=2)+'\n');print(dict(checks=len(rows),correct=sum(r['correct'] for r in rows)))
if __name__=='__main__':main()
