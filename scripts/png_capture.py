#!/usr/bin/env python3
"""Bounded native PNG metadata/chunk assembly and passive RGBA8 validation."""
import base64,json,struct,zlib
MAX_BYTES=16*1024*1024+65536
MAX_PIXELS=4194304
CHUNK=32768
def require(ok,why):
    if not ok:raise ValueError(why)
def decode_png(data,expected=None,allow_rgb=False,reconstruct=False):
    require(0<len(data)<=MAX_BYTES and data[:8]==b'\x89PNG\r\n\x1a\n','PNG signature/byte budget')
    at=8;header=False;idat=False;ended=False;chunks=0;raw=bytearray();d=zlib.decompressobj();limit=0;stride=0;color=0;w=h=0
    while at<len(data):
        require(at+12<=len(data) and not ended,'PNG chunk framing')
        n=struct.unpack_from('>I',data,at)[0];kind=bytes(data[at+4:at+8]);end=at+12+n
        require(end<=len(data),'PNG chunk length');payload=data[at+8:at+8+n]
        require(zlib.crc32(payload,zlib.crc32(kind))&0xffffffff==struct.unpack_from('>I',data,at+8+n)[0],'PNG chunk CRC')
        if kind==b'IHDR':
            require(not header and chunks==0 and n==13,'PNG IHDR order')
            w,h,depth,color,comp,filt,interlace=struct.unpack('>IIBBBBB',payload)
            require(0<w<=16384 and 0<h<=16384 and w*h<=MAX_PIXELS and depth==8 and color in ([2,6] if allow_rgb else [6]) and (comp,filt,interlace)==(0,0,0),'PNG pixel/format budget')
            if expected is not None:require((w,h)==(expected['width'],expected['height']),'PNG dimensions differ from capture')
            stride=1+w*(4 if color==6 else 3);limit=h*stride;header=True
        elif kind==b'IDAT':
            require(header,'PNG IDAT order');raw.extend(d.decompress(payload,limit+1-len(raw)));idat=True
            require(len(raw)<=limit and not d.unused_data and not d.unconsumed_tail,'PNG inflated budget/trailing stream')
        elif kind==b'IEND':require(header and idat and n==0,'PNG IEND order');ended=True
        else:raise ValueError('PNG non-normalized/active/unknown chunk')
        at=end;chunks+=1;require(chunks<=4096,'PNG chunk count budget')
    require(ended and d.eof and len(raw)==limit and not d.unused_data and not d.unconsumed_tail,'PNG exact inflated size/termination')
    require(all(raw[i]<=4 for i in range(0,limit,stride)),'PNG row filters')
    if not reconstruct:return {'width':w,'height':h,'color':color}
    bpp=4 if color==6 else 3;rows=bytearray(w*h*bpp);previous=bytearray(w*bpp)
    for y in range(h):
        mode=raw[y*stride];row=bytearray(raw[y*stride+1:(y+1)*stride])
        for x in range(len(row)):
            a=row[x-bpp] if x>=bpp else 0;b=previous[x];c=previous[x-bpp] if x>=bpp else 0
            if mode==1:predict=a
            elif mode==2:predict=b
            elif mode==3:predict=(a+b)//2
            elif mode==4:
                p=a+b-c;pa=abs(p-a);pb=abs(p-b);pc=abs(p-c);predict=a if pa<=pb and pa<=pc else b if pb<=pc else c
            else:predict=0
            row[x]=(row[x]+predict)&255
        rows[y*w*bpp:(y+1)*w*bpp]=row;previous=row
    if bpp==3:
        rgba=bytearray(w*h*4)
        for i in range(w*h):rgba[i*4:i*4+3]=rows[i*3:i*3+3];rgba[i*4+3]=255
    else:rgba=rows
    return {'width':w,'height':h,'color':color,'rgba':rgba}
def capture_png(tool,session):
    response=tool('render_png',session=session);meta=json.loads(response['page']['result'])
    require(set(meta)=={'mime','frame','bytes','width','height','revision','chunk_bytes'} and meta['mime']=='image/png','PNG capture metadata')
    require(isinstance(meta['frame'],str) and 0<len(meta['frame'])<=128,'PNG frame reference')
    require(all(type(meta[k]) is int for k in ['bytes','width','height','revision','chunk_bytes']),'PNG metadata types')
    require(0<meta['bytes']<=MAX_BYTES and 0<meta['width']<=16384 and 0<meta['height']<=16384 and meta['width']*meta['height']<=MAX_PIXELS and meta['revision']>=0 and meta['chunk_bytes']==CHUNK,'PNG capture bounds')
    data=bytearray(meta['bytes'])
    for offset in range(0,meta['bytes'],CHUNK):
        value=tool('read_png',session=session,frame=meta['frame'],offset=offset,length=CHUNK);c=json.loads(value['page']['result']);count=min(CHUNK,len(data)-offset)
        require(set(c)=={'frame','mime','encoding','offset','bytes','total_bytes','revision','width','height','data'},'PNG chunk schema')
        require(all(type(c[k]) is int for k in ['offset','bytes','total_bytes','revision','width','height']),'PNG chunk numeric types')
        require(c['frame']==meta['frame'] and c['mime']=='image/png' and c['encoding']=='base64' and c['offset']==offset and c['bytes']==count and c['total_bytes']==len(data) and c['revision']==meta['revision'] and c['width']==meta['width'] and c['height']==meta['height'] and isinstance(c['data'],str) and len(c['data'])<=44*1024,'PNG chunk bounds/state')
        chunk=base64.b64decode(c['data'],validate=True);require(len(chunk)==count,'PNG chunk decoded size');data[offset:offset+count]=chunk
    decode_png(data,meta);return meta,data
