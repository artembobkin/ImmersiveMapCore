#!/usr/bin/env python3
# Copyright (c) 2025-2026 Artem Bobkin.
# SPDX-License-Identifier: MIT
"""Build the broadleaf KTX 1 texture with an illustrated close view.

Usage: make_broadleaf_brush.py tree_broadleaf_brush.ktx
Only the finest level contains individual leaves. The others come directly
from the original broadleaf wash, preserving distant trees and sprites.
"""
import math, random, struct, zlib, sys
random.seed(15)
u = random.uniform
N = 128
pixels = [[121.0]*N for _ in range(N)]

def dab(x,y,a,b,tilt,light,soft):
    for j in range(int(y-a-b),int(y+a+b)+1):
        for i in range(int(x-a),int(x+a)+1):
            dx = (i-x)/a
            dy = (j-y-tilt*(i-x))/b
            d = dx*dx+dy*dy
            if d < 1:
                w = min(1,(1-d)/soft)
                pixels[j%N][i%N] = pixels[j%N][i%N]*(1-w)+light*w

for _ in range(25):
    dab(u(0,N),u(0,N),u(10,28),u(9,20),u(-.42,.42),u(80,155),1)
for _ in range(24):
    x,y = u(0,N),u(0,N)
    scale = u(1.05,1.78)
    slant = u(-.45,.45)
    tone = u(115,162)
    spray = []
    for k in range(random.choice([2,3,3,4])):
        dx = (k-1)*7*scale
        spray.append((x+dx,y+dx*slant+u(-3,3),u(4,8)*scale,u(4,7)*scale,slant+u(-.55,.55)))
    for a,b,c,e,f in spray:
        dab(a,b+4.8*scale,c*1.28,e*1.2,f, tone*.60,.96)
    for a,b,c,e,f in spray:
        dab(a,b,c,e,f,tone+u(-7,7),.49)
mean = sum(map(sum,pixels))/N**2
# The tree seen at a distance, unchanged down to the original quantisation.
base = [[round(v-mean+128) for v in row] for row in pixels]

def unorm_average(total):
    # Match the old GPU mip chain, quantising the average via float32.
    value, = struct.unpack('<f', struct.pack('<f', total / (4 * 255)))
    return round(value * 255)

def downsample(field, *, unorm=False):
    n = len(field)
    result = []
    for y in range(0, n, 2):
        row = []
        for x in range(0, n, 2):
            total = field[y][x] + field[y+1][x] + field[y][x+1] + field[y+1][x+1]
            row.append(unorm_average(total) if unorm else round(total / 4))
        result.append(row)
    return result

def write_ktx(path, detail):
    # One KTX 1 face, GL_UNSIGNED_BYTE, GL_RED, GL_R8. Store every mip.
    result = bytearray(b'\xabKTX 11\xbb\r\n\x1a\n')
    result.extend(struct.pack('<13I', 0x04030201, 0x1401, 1, 0x1903, 0x8229, 0x1903,
                              N, N, 0, 0, 1, N.bit_length(), 0))
    field = base
    while field:
        n = len(field)
        rows = detail if n == N else field
        data = b''.join(bytes(row)+bytes(-n % 4) for row in rows)
        result.extend(struct.pack('<I',len(data)))
        result.extend(data)
        if n == 1:
            break
        field = downsample(field, unorm=True)
    with open(path, 'wb') as output:
        output.write(result)

# Short sprays of leaves picked out along the arcs of the larger boughs.
# Render the finest mip at four samples per axis so curves survive filtering.
from math import sin, cos, pi
random.seed(663)
S = 4
W = N*S
layer = [[0.0]*W for _ in range(W)]

def leaf(x, y, angle, length, radius, bend, tone, shade=False):
    c,s = cos(angle), sin(angle)
    cx,cy = x+c*length*.5,y+s*length*.5
    rx,ry = abs(c)*length*.5+abs(s)*radius*1.5,abs(s)*length*.5+abs(c)*radius*1.5
    for j in range(math.floor((cy-ry)*S), math.ceil((cy+ry)*S)):
        dy = (j+.5)/S - y
        for i in range(math.floor((cx-rx)*S), math.ceil((cx+rx)*S)):
            dx = (i+.5)/S - x
            t = (dx*c+dy*s)/length
            if t<=0 or t>=1: continue
            h = 4*t*(1-t)
            q = (dy*c-dx*s)/radius - bend*h
            w = h*(.80+.35*t)
            if q*q >= w*w: continue
            if shade:
                v = tone*(1-q*q/(w*w))
                layer[j%W][i%W] = min(v,layer[j%W][i%W])
            else:
                v = tone + (t-.5)*22 - (16 if q > 0 else -10)
                layer[j%W][i%W] = v


def bough(x,y,a,size,shade=False):
    # Alternate the blades along a curved shoot. Leave some open areas
    # where just the shading of the canopy underneath shows through.
    curve = u(-.9,.9)
    n = random.choice((4,5,6,7))
    blades = []
    twigs = []
    direction = a
    start = u(-47,-21) if shade else u(-2,10)
    for k in range(n):
        side = 1 if k%2 else -1
        t = k / n
        direction = a+t*curve
        length = size * u(10,14)*(1-.16*t)
        angle = direction + side*(u(1.03,1.37)-.44*t)
        v = start + u(-25,-4) if shade else start + u(8,39) + t*6
        blades.append((x,y,angle,length,length*u(.22,.31),-side*u(.16,.42),v))
        step = size*u(3.2,4.9)
        twigs.append((x,y,direction,step))
        x += cos(direction)*step
        y += sin(direction)*step
    blades.append((x,y,direction,size*12,size*3.1,u(-.4,.4),-38 if shade else 35))
    if not shade:
        for bx,by,ang,l,r,b,tone in blades:
            leaf(bx+.3,by+2.25,ang,l*1.05,r*1.26,b,-34,True)
    for bx,by,ang,l in twigs:
        leaf(bx-cos(ang)*.8,by-sin(ang)*.8,ang,l+1.6,.72,0,-47 if shade else -26)
    for bx,by,ang,l,r,b,tone in blades:
        leaf(bx,by,ang,l,r,b,tone)

for x,y,a,size in [
 (6,10,203,.83),(52,29,200,1.22),(65,38,292,1.0),(104,7,5,.85),
 (25,63,285,.95),(45,67,165,1.32),(79,59,332,.95),
 (26,119,232,1.31),(89,81,-159,1.07),(108,88,-57,1.23),
 (40,111,-9,1.1),(97,112,9,1.04)
]: bough(x,y,math.radians(a),size,True)
for x,y,a,size in [
 (12,22,5,1.12),(41,5,-36,.83),(84,28,-33,1.13),
 (23,55,-136,1.2),(85,57,198,1.3),(98,43,-13,.94),
 (16,78,172,.89),(28,86,-32,1.14),(100,95,-156,1.13),
 (25,103,165,1.17),(67,111,178,1.08),(87,105,-21,.92)
]: bough(x,y,math.radians(a),size)

def finish():
    co = layer
    while len(co)>N:
        co = downsample(co)
    avg = sum(map(sum,co))/(N*N)
    return [[max(0,min(255, round(base[y][x]+co[y][x]-avg))) for x in range(N)] for y in range(N)]
detail = finish()
write_ktx(sys.argv[1],detail)
