#!/usr/bin/env python3
"""Bounded passive-SVG decoder for the untrusted worker's vector export."""
import base64,gzip,io,json,re,struct,zlib,xml.etree.ElementTree as ET
MAX_BYTES=192*1024
NS='{http://www.w3.org/2000/svg}'
ATTRS={'svg':{'width','height','viewBox'},'rect':{'x','y','width','height','fill'},'path':{'id','d'},'use':{'href','x','y','transform','fill'},'defs':set(),'g':{'transform','fill'},'image':{'x','y','width','height','preserveAspectRatio','href'}}
def require(ok,why):
    if not ok:raise ValueError(why)
def validate_png_uri(value):
    prefix='data:image/png;base64,'
    require(value.startswith(prefix) and len(value)<=256*1024+len(prefix),'SVG raster URI/bound')
    b=base64.b64decode(value[len(prefix):],validate=True)
    require(0<len(b)<=192*1024 and b[:8]==b'\x89PNG\r\n\x1a\n','SVG raster PNG signature/bound')
    at=8;chunks=0;header=False;ended=False;idat=False;compressed=bytearray();expected=0;stride=0
    while at<len(b):
        require(at+12<=len(b) and not ended,'SVG PNG chunk framing')
        n=struct.unpack_from('>I',b,at)[0];kind=b[at+4:at+8];end=at+12+n
        require(end<=len(b),'SVG PNG chunk length');data=b[at+8:at+8+n]
        require(zlib.crc32(kind+data)&0xffffffff==struct.unpack_from('>I',b,at+8+n)[0],'SVG PNG CRC')
        if kind==b'IHDR':
            require(not header and chunks==0 and n==13,'SVG PNG header')
            w,h,depth,color,comp,filt,interlace=struct.unpack('>IIBBBBB',data)
            require(0<w<=4096 and 0<h<=4096 and w*h<=2097152 and (depth,color,comp,filt,interlace)==(8,6,0,0,0),'SVG PNG pixel/format bound')
            stride=1+4*w;expected=h*stride;header=True
        elif kind==b'IDAT':
            require(header,'SVG PNG data order');compressed.extend(data);idat=True
        elif kind==b'IEND':
            require(header and idat and n==0,'SVG PNG end');ended=True
        else:raise ValueError('SVG PNG non-normalized/unknown chunk')
        at=end;chunks+=1;require(chunks<=4096,'SVG PNG chunk bound')
    require(ended,'SVG PNG missing end')
    d=zlib.decompressobj();pixels=d.decompress(compressed,expected+1)
    require(len(pixels)==expected and d.eof and not d.unused_data and not d.unconsumed_tail,'SVG PNG inflated size/framing')
    require(all(pixels[i]<=4 for i in range(0,expected,stride)),'SVG PNG row filters')
    return w*h*4
def decode_preview(value,revision=None,viewport=None):
    require(isinstance(value,str) and len(value)<=64*1024,'SVG wire bound')
    d=json.loads(value);require(set(d)=={'mime','encoding','uncompressed_bytes','data','revision','viewport'} and d['mime']=='image/svg+xml' and d['encoding']=='gzip+base64','SVG transport schema')
    require(type(d['uncompressed_bytes']) is int and 0<d['uncompressed_bytes']<=MAX_BYTES and isinstance(d['data'],str) and len(d['data'])<=61*1024,'SVG declared bounds')
    require(type(d['revision']) is int and d['revision']>=0 and isinstance(d['viewport'],dict) and set(d['viewport'])=={'width','height'},'SVG state metadata')
    require(all(type(d['viewport'][k]) is int for k in ['width','height']),'SVG viewport types')
    if revision is not None:require(d['revision']==revision,'Stale SVG document revision')
    if viewport is not None:require(d['viewport']==viewport,'Stale SVG viewport')
    compressed=base64.b64decode(d['data'],validate=True);require(len(compressed)<=44*1024,'SVG compressed bound')
    with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as f:raw=f.read(MAX_BYTES+1)
    require(len(raw)==d['uncompressed_bytes'] and len(raw)<=MAX_BYTES,'SVG expanded bound')
    require(b'<!' not in raw and b'<?' not in raw,'SVG declarations are forbidden')
    root=ET.fromstring(raw);require(root.tag==NS+'svg','SVG root namespace')
    width=int(root.attrib['width']);height=int(root.attrib['height']);require(0<width<=16384 and 0<height<=16384 and width*height<=4194304,'SVG viewport bound')
    require(d['viewport']=={'width':width,'height':height} and root.attrib.get('viewBox')==f'0 0 {width} {height}','SVG root differs from viewport')
    ids=set();refs=[];nodes=0;raster_bytes=0;rasters=0
    for e in root.iter():
        nodes+=1;require(nodes<=16384,'SVG node bound');require(e.tag.startswith(NS),'SVG namespace');tag=e.tag[len(NS):];require(tag in ATTRS and set(e.attrib)<=ATTRS[tag],'SVG active/unknown element or attribute')
        require(not (e.text or '').strip() and not (e.tail or '').strip(),'SVG literal text is forbidden')
        if tag=='image':
            require(set(e.attrib)==ATTRS['image'] and e.attrib['preserveAspectRatio']=='none','SVG raster attributes')
            raster_bytes+=validate_png_uri(e.attrib['href']);rasters+=1
            require(raster_bytes<=32*1024*1024 and rasters<=128,'SVG raster aggregate budget')
        for k,v in e.attrib.items():
            if tag=='image' and k in ['href','preserveAspectRatio']:continue
            require(all(abs(float(n))<=10000000 for n in re.findall(r'[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?',v)),'SVG numeric bound')
            if k=='id':require(re.fullmatch(r'g[0-4]x\d{1,5}',v) and v not in ids,'SVG glyph id');ids.add(v)
            elif k=='href':require(re.fullmatch(r'#g[0-4]x\d{1,5}',v),'SVG external reference');refs.append(v[1:])
            elif k=='d':require(len(v)<=16*1024 and re.fullmatch(r'[MLQCZ0-9eE+., -]*',v),'SVG glyph path')
            elif k=='fill':require(v=='white' or re.fullmatch(r'rgba?\([0-9., %]+\)',v),'SVG paint color')
            elif k=='transform':require(re.fullmatch(r'(?:translate|scale)\([0-9eE+., -]+\)(?: (?:translate|scale)\([0-9eE+., -]+\))*',v),'SVG transform')
            else:require(re.fullmatch(r'[0-9eE+., %\-]+',v),'SVG numeric attribute')
    require(set(refs)<=ids,'SVG missing glyph definitions')
    return raw.decode('utf-8')
