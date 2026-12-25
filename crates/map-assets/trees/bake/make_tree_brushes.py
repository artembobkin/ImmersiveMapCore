#!/usr/bin/env python3
# Copyright (c) 2025-2026 Artem Bobkin.
# SPDX-License-Identifier: MIT
"""Build single-channel KTX1 brushes with full mip chains. Usage: make_tree_brushes.py OUTPUT_DIRECTORY"""
from math import sin,cos,pi,hypot,tau,floor,ceil,exp,atan2
from random import Random
import struct,sys
from pathlib import Path

def write(path, pixels):
    def average(rows):
        h,w = len(rows),len(rows[0])
        return [[round(sum(rows[(y+j)%h][(x+i)%w] for j in range(2) for i in range(2))*.25)
                 for x in range(0,w,2)] for y in range(0,h,2)]
    h,w = len(pixels),len(pixels[0])
    result = bytearray(b'\xabKTX 11\xbb\r\n\x1a\n')
    result.extend(struct.pack('<13I',0x04030201,0x1401,1,0x1903,0x8229,0x1903,w,h,0,0,1,max(w,h).bit_length(),0))
    while True:
        pad = bytes(-len(pixels[0])%4)
        data = b''.join(bytes(row)+pad for row in pixels)
        result.extend(struct.pack('<I',len(data)))
        result.extend(data)
        if len(pixels)==len(pixels[0])==1:
            break
        pixels = average(pixels)
    path.write_bytes(result)
    print(path.name,w,h,len(result),'bytes')

def clamp(x):
    return max(0,min(255,round(x)))

def palm():
    # The bark occupies the first eight columns. The rest of the brush
    # follows the main vein and the broad strokes branching from it.
    def sample(x,t):
        if x<8:
            k=t*12+2*t*t
            h=k-floor(k)
            return -.39*exp(-((h-.22)/.133)**2)+.30*exp(-((h-.45)/.224)**2)+.06*sin(79*t)
        u=(x-36)/28-.038*sin(7*t)
        q=abs(u)
        s=1 if u>0 else -1
        phase=(t-.173*q-.067*q*q)*6.2+.136*s+.18*sin(t*7)
        f=phase-floor(phase)
        l=-.042*s+.10-.235*q*q+.064*sin(t*4-.7)-.11*(1-t)**2
        l+=min(q*4,1)*(.075*exp(-((f-.49)/.32)**2)-.146*exp(-((f-.219)/.12)**2)+.029*sin(phase*4))
        l+=.089*exp(-(u/.08)**2)-.058*exp(-((u-.111)/.06)**2)
        return l
    return [[clamp(128+237*sample(x+.5,(y+.5)/128)) for x in range(64)] for y in range(128)]

N = 128

class Canopy:
    def __init__(self):
        self.field = [[0.]*N for j in range(N)]

    def stroke(self,x,y,ang,r,w,tone,feather=.35,bend=.0):
        c,s = cos(ang),sin(ang)
        rx,ry = abs(c*r)+abs(s*w)*1.5,abs(s*r)+abs(c*w)*1.5
        for j in range(floor(y-ry),ceil(y+ry)+1):
            row = self.field[j%N]
            for i in range(floor(x-rx),ceil(x+rx)+1):
                a = ((i-x)*c+(j-y)*s)/r
                b = ((j-y)*c-(i-x)*s)/w + a*a*bend
                d = 1-a*a-b*b
                if d>0:
                    p = i%N
                    row[p] += min(1,d/feather)*(tone-row[p])

    def result(self):
        mean = sum(map(sum,self.field))/N**2
        return [[clamp(128+v-mean) for v in row] for row in self.field]

def umbrella_pine():
    rng = Random(451)
    u = rng.uniform
    brush = Canopy()
    st = brush.stroke
    for i in range(50):
        st(u(0,N),u(0,N),u(-.68,.68),u(10,31),u(10,20),u(-38,37),1)
    for i in range(30):
        x,y,a = u(0,N),u(0,N),u(-.36,.36)
        tone = u(3,36)
        spray = [(x+t*cos(a),y+t*sin(a)+u(-3,3),a+u(-.4,.4),u(6,14),u(4,8)) for t in (-9,0,8,15)]
        for xx,yy,aa,r,w in spray:
            st(xx,yy+4,aa,r*1.13,w*1.22,tone-73,.9)
        for xx,yy,aa,r,w in spray:
            st(xx,yy,aa,r,w,tone+u(-10,10),.65)
    for i in range(44):
        x,y = u(0,N),u(0,N)
        ang = u(-1,.28) if i%2==0 else u(pi-.26,pi+1.)
        size = u(.74,1.27)
        tone = u(18,56) if i%3 else u(-63,-29)
        st(x+cos(ang)*7,y+sin(ang)*7,ang,9,.83,tone*.3-16,.45)
        for j in range(6):
            side = -1 if j%2 else 1
            t = j/8
            a = ang+side*(1.08-.57*t)
            r = size*5.2
            w = size*2.05
            xx = x+cos(ang)*t*15+cos(a)*r
            yy = y+sin(ang)*t*15+sin(a)*r
            st(xx,yy+1.9,a,r,w*1.34,tone-54,.7)
            st(xx,yy,a,r,w,tone+u(-12,12),.55,.34*side)
    return brush.result()

def acacia():
    rng=Random(312)
    u=rng.uniform
    brush=Canopy()
    for _ in range(27):
        brush.stroke(u(0,128),u(0,128),u(-.5,.5),u(18,39),u(11,21),u(-28,31),.96)
    for _ in range(36):
        x,y=u(0,128),u(0,128)
        a=u(-.6,.45)
        clumps=[(x+d*cos(a),y+d*sin(a)+u(-4,3),a+u(-.4,.4),u(6,12),u(4,7)) for d in (-8,0,8)]
        for xx,yy,ang,rx,ry in clumps:
            brush.stroke(xx+1,yy+3,ang,rx*1.13,ry*1.11,u(-34,-18),.64)
        for xx,yy,ang,rx,ry in clumps:
            brush.stroke(xx,yy,ang,rx,ry,u(11,35),.76)
            brush.stroke(xx-1,yy-2,ang,rx*.74,ry*.54,u(23,40),.82)
    return brush.result()

def conifer():
    rng = Random(712)
    u = rng.uniform
    brush = Canopy()
    st = brush.stroke
    # Feathered tips on a common whorl. The upper boughs overlap the lower.
    for k,n in enumerate([14,11,6]):
        for i in range(n):
            a = (i+u(-.12,.12))*tau/n+k*1.76
            r = (41-11*k)+u(-4,4)
            x,y = 64+r*cos(a),64+r*sin(a)
            span = 20-3*k
            st(x,y,a,span*1.16,12-k*1.7,-42,.84)
        for i in range(n):
            a = (i+u(-.14,.14))*tau/n+k*1.76
            c,s = cos(a),sin(a)
            radius = 42-12*k+u(-3,3)
            x,y = 64+radius*c,64+radius*s
            base = u(-17,24)
            st(x,y,a,22-4*k,10-2*k,base,.74)
            for j in range(11):
                t = j/11
                side = (-1)**j
                l = (9-1.3*k)*(1-.27*t)
                angle = a+side*(1.18-.74*t)
                dx,dy = cos(angle)*l,sin(angle)*l
                xx = x+(t-.53)*(32-k*5)*c+dx*.78
                yy = y+(t-.53)*(32-k*5)*s+dy*.78
                st(xx+c*2,yy+s*2,angle,l,3.5,base-46,.72)
                st(xx,yy,angle,l,2.55,base+t*26+u(3,26),.60,-side*.37)
            st(x,y,a,20-4*k,1.2,base+30,.75)
    return brush.result()

if __name__=='__main__':
    dest = Path(sys.argv[1])
    dest.mkdir(exist_ok=True,parents=True)
    for name,pixels in [('conifer',conifer()),('umbrella_pine',umbrella_pine()),('acacia',acacia()),('palm',palm())]:
        write(dest/('tree_'+name+'_brush.ktx'),pixels)
