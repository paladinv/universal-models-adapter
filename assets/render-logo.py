"""Render the geometric logo into platform icon sizes without third-party dependencies."""
import math, struct, zlib
from pathlib import Path

def png(path, pixels, n, alpha=False):
    def chunk(tag, data):
        return struct.pack('>I',len(data))+tag+data+struct.pack('>I',zlib.crc32(tag+data)&0xffffffff)
    if alpha:
        rgba=bytearray(n*n*4)
        rgba[0::4]=pixels[0::3];rgba[1::4]=pixels[1::3];rgba[2::4]=pixels[2::3];rgba[3::4]=b'\xff'*(n*n)
        pixels=rgba
    stride=n*(4 if alpha else 3)
    raw=b''.join(b'\x00'+pixels[y*stride:(y+1)*stride] for y in range(n))
    Path(path).write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',n,n,8,6 if alpha else 2,0,0,0))+chunk(b'IDAT',zlib.compress(raw,9))+chunk(b'IEND',b''))

def rgb(s): return tuple(int(s[i:i+2],16) for i in (0,2,4))

def render(n):
    scale=n/1024; pix=bytearray(n*n*3)
    for y in range(n):
        for x in range(n):
            t=(x+y)/(2*n); c=tuple(round(a+(b-a)*t) for a,b in zip(rgb('152b38'),rgb('09171f'))); i=3*(y*n+x);pix[i:i+3]=bytes(c)
    def paint(x,y,c):
        if 0<=x<n and 0<=y<n: i=(y*n+x)*3; pix[i:i+3]=bytes(c)
    def circle(x,y,r,c):
        x*=scale;y*=scale;r*=scale
        for yy in range(max(0,int(y-r)),min(n,math.ceil(y+r))):
            for xx in range(max(0,int(x-r)),min(n,math.ceil(x+r))):
                if (xx-x)**2+(yy-y)**2<=r*r: paint(xx,yy,c)
    def line(x,y,x2,y2,w,c):
        count=max(1,int(math.hypot(x2-x,y2-y)*scale/3))
        for i in range(count+1): t=i/count;circle(x+(x2-x)*t,y+(y2-y)*t,w/2,c)
    def polygon(points,c):
        pts=[(x*scale,y*scale) for x,y in points]
        for y in range(max(0,int(min(p[1] for p in pts))),min(n,math.ceil(max(p[1] for p in pts)))):
            crossings=[]
            for (x1,y1),(x2,y2) in zip(pts,pts[1:]+pts[:1]):
                if (y1<=y<y2) or (y2<=y<y1): crossings.append(x1+(y-y1)*(x2-x1)/(y2-y1))
            crossings.sort()
            for a,b in zip(crossings[::2],crossings[1::2]):
                for x in range(max(0,math.ceil(a)),min(n,math.ceil(b))):paint(x,y,c)
    for x,y in [(512,190),(811,331),(811,693),(512,834),(213,693),(213,331)]:
        line(x,y,512,512,28,rgb('78dbc4'));circle(x,y,40,rgb('98e8d4'))
    polygon([(512,292),(694,397),(512,503),(330,397)],rgb('c7f8e9'))
    polygon([(330,397),(512,503),(512,732),(330,627)],rgb('4cbf9d'))
    polygon([(512,503),(694,397),(694,627),(512,732)],rgb('77ddc0'))
    return pix

if __name__=='__main__':
    png('assets/logo.png',render(1024),1024)
    png('desktop/src-tauri/icons/icon.png',render(512),512,True)
    png('desktop/src-tauri/icons/32x32.png',render(32),32,True)
    png('desktop/src-tauri/icons/128x128.png',render(128),128,True)
    png('desktop/src-tauri/icons/128x128@2x.png',render(256),256,True)
    data=Path('desktop/src-tauri/icons/128x128@2x.png').read_bytes()
    Path('desktop/src-tauri/icons/icon.ico').write_bytes(struct.pack('<HHHBBBBHHII',0,1,1,0,0,0,0,1,32,len(data),22)+data)

    entries=[(b'ic07',Path('desktop/src-tauri/icons/128x128.png').read_bytes()),(b'ic08',Path('desktop/src-tauri/icons/128x128@2x.png').read_bytes()),(b'ic09',Path('desktop/src-tauri/icons/icon.png').read_bytes()),(b'ic10',Path('assets/logo.png').read_bytes())]
    payload=b''.join(tag+struct.pack('>I',len(d)+8)+d for tag,d in entries)
    Path('desktop/src-tauri/icons/icon.icns').write_bytes(b'icns'+struct.pack('>I',len(payload)+8)+payload)
