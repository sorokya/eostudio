"""Draws the EO Studio application icon (a brush painting the crescent moon) in
every size and writes crates/eostudio/assets/eostudio-{16,24,32,48,64,128,256}.png
and eostudio.ico. Own artwork; run: python3 -I tools/app-icon.py <assets folder>"""
import math, os, struct, sys, zlib
K=(0,0,0)
H=lambda s: tuple(int(s[i:i+2],16) for i in(0,2,4))
class Img:
    def __init__(s,n=32): s.n=n; s.p={}
    def put(s,part,outline=True,ol=K):
        if outline:
            for (x,y) in list(part):
                for dx,dy in((1,0),(-1,0),(0,1),(0,-1)):
                    q=(x+dx,y+dy)
                    if q not in part: s.p[q]=ol
        s.p.update(part); return s
    def png(s,f):
        n=s.n; r=b''
        for y in range(n):
            r+=b'\0'+b''.join(bytes(s.p[(x,y)])+b'\xff' if (x,y) in s.p else b'\0\0\0\0' for x in range(n))
        c=lambda t,d: struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
        open(f,'wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',n,n,8,6,0,0,0))+c(b'IDAT',zlib.compress(r,9))+c(b'IEND',b''))
def shade(fn,n=32):
    d={}
    for y in range(-2,n+2):
        for x in range(-2,n+2):
            c=fn(x,y)
            if c: d[(x,y)]=c
    return d
Y1,Y2,Y3,Y4=H('ffe06a'),H('ffba4e'),H('dd9208'),H('a86400')
def moon(ox=15.5,oy=16.0,R=14.2,ix=20.8,iy=10.2,r=11.0):
    def f(x,y):
        d=math.hypot(x-ox,y-oy); e=math.hypot(x-ix,y-iy)
        if d>R or e<r: return None
        ang=(x-ox)-(y-oy)
        if e<r+2.6 : return Y3
        if d>R-3.6 and x-ox<9 and not(y-oy<-11 and x-ox>-2): return Y1
        return Y2
    return shade(f)
def rot(x,y,tx,ty,sx=1):  # along (up-right if sx=1, up-left if -1), across
    dx=(x-tx)*sx; dy=y-ty
    return dx-dy, dx+dy

WHITE={Y1:H('ffffff'),Y2:H('e4e6ee'),Y3:H('a8acbc')}
GOLD=[H('fff0a0'),H('ffb020'),H('b86c00')]; STEEL=[H('ffffff'),H('c8c8d0'),H('80808c')]; RED=[H('ff7a6a'),H('d8281c'),H('8e0f0c')]
def brush(tx,ty,L,k,n):
    def f(x,y):
        a,b=rot(x,y,tx,ty)
        if a<0 or a>L*k: return None
        w=round(min(4*k,a/2)) if a<11*k else round(3*k) if a<18*k else round(2*k) if a<(L-3)*k else max(1,round(k))
        if abs(b)>w: return None
        t=0 if b<=-w+1 else 2 if b>=w-1 else 1
        return (GOLD if a<11*k else STEEL if a<18*k else RED)[t]
    return shade(f,n)
def icon(n,brush_at,length=31):
    k=n/32; o=(k-1)/2
    m={}
    for y in range(n):
        for x in range(n):
            u,v=(x-o)/k,(y-o)/k
            d=math.hypot(u-15.5,v-16.0); e=math.hypot(u-20.8,v-10.2)
            if d>14.2 or e<11.0: continue
            c=Y3 if e<13.6 else Y1 if d>10.6 and u<24.5 and not(v<5 and u>13.5) else Y2
            edge=15+(1 if int(x/max(1,round(k)))%4 in(1,2) else 0)
            m[(x,y)]=WHITE[c] if v<edge else c
    i=Img(n).put(m)
    if n>=48:  # a thicker outline keeps the weight of the small sizes
        i.p={}; grow={(x+dx,y+dy) for x,y in m for dx in(-1,0,1) for dy in(-1,0,1)}
        i.put({q:K for q in grow},False); i.put(m,False)
    b=brush(*brush_at,length,k,n); i.put(b); return i
# The 16 px size is drawn separately; a scaled one is unreadable.
def moon16(): return shade(lambda x,y: None if math.hypot(x-7.3,y-8)>6.6 or math.hypot(x-10.2,y-5.2)<5.2 else Y3 if math.hypot(x-10.2,y-5.2)<6.1 else Y1 if math.hypot(x-7.3,y-8)>5.2 and x<9 else Y2,16)
def stick(tx,ty,L,sx,bands,wide=1):
    def f(x,y):
        a,b=rot(x,y,tx,ty,sx)
        if a<0 or a>L or abs(b)>(1 if a>1 else 0): return None
        for lim,cs in bands:
            if a<=lim: return H(cs[0 if b<=0 else 1])
    return shade(f,16)
def icon16():
    m=moon16()
    h={q:(c if q[1]>=8 else {Y1:H('ffffff'),Y2:H('dfe2ea'),Y3:H('a8acbc')}[c]) for q,c in m.items()}
    i=Img(16).put(h)
    i.put(stick(5,8,14,1,[(4,('ffc840','c87c00')),(6,('ffffff','80808c')),(99,('f04838','8e0f0c'))]))
    return i
def zoom(img,k):
    o=Img(img.n*k)
    o.p={(x*k+i,y*k+j):c for (x,y),c in img.p.items() for i in range(k) for j in range(k)}
    return o
if __name__=='__main__':
    out=sys.argv[1]; i32=icon(32,(9,17))
    sizes={16:icon16(),24:icon(24,(6,12),29),32:i32,48:icon(48,(14,25)),64:zoom(i32,2),128:zoom(i32,4),256:zoom(i32,8)}
    data={}
    for n,i in sizes.items():
        assert all(0<=x<n and 0<=y<n for x,y in i.p),n
        f=os.path.join(out,f'eostudio-{n}.png'); i.png(f); data[n]=open(f,'rb').read()
    pick=[16,24,32,48,256]; at=6+16*len(pick); head=struct.pack('<HHH',0,1,len(pick)); body=b''
    for n in pick:
        # BMP entries for the small sizes (every resource compiler reads them), PNG for 256.
        d=data[n]
        if n<256:
            i=sizes[n].p; row=((n+31)//32)*4
            d=struct.pack('<IiiHHIIiiII',40,n,2*n,1,32,0,0,0,0,0,0)
            for y in range(n-1,-1,-1):
                for x in range(n): d+=bytes((*reversed(i[(x,y)]),255)) if (x,y) in i else b'\0\0\0\0'
            for y in range(n-1,-1,-1):
                bits=''.join('0' if (x,y) in i else '1' for x in range(n)).ljust(row*8,'0')
                d+=int(bits,2).to_bytes(row,'big')
        head+=struct.pack('<BBBBHHII',n%256,n%256,0,0,1,32,len(d),at+len(body)); body+=d
    open(os.path.join(out,'eostudio.ico'),'wb').write(head+body)
