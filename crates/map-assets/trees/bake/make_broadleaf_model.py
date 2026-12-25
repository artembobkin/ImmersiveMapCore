#!/usr/bin/env python3
# Copyright (c) 2025-2026 Artem Bobkin.
# SPDX-License-Identifier: MIT
"""Writes the broadleaf tree in the format of ../README.md: the five overlapping
masses of its crown and a forked trunk. Usage: make_broadleaf_model.py
OUTPUT_FILE. Needs nothing but Python."""
import math, struct, sys
from math import cos, sin, tau
S = 8.1
CAP_RADIUS_UNIT = 4.0
# The version of ../README.md, which the engines' readers check.
FORMAT_VERSION = 2

def lobes():
    # Azimuth, distance from trunk, height and radius in tree heights.
    layout = [(1.08, .066, .712, .288),
              (.15, .189, .577, .262),
              (1.25, .233, .607, .184),
              (2.47, .159, .579, .286),
              (4.38, .169, .595, .279)]
    return [(r*cos(a)*S, r*sin(a)*S, z*S, rad*S) for a,r,z,rad in layout]

def level(near):
    V, I, L = [], [], lobes()
    zb = min(z-r for _,_,z,r in L)
    zt = max(z+r for _,_,z,r in L)
    for i,(x,y,z,r) in enumerate(L):
        base = len(V)
        shading = ((z-zb)/(zt-zb), 0, r/CAP_RADIUS_UNIT, r/(zt-zb))
        V.append(((x,y,z),(0,0,0,0),shading))
        # The smallest cap needs two fewer edges. The crown costs 78 triangles.
        sides = (16, 16, 14, 16, 16)[i] if near else 9
        for j in range(sides):
            a = tau*j/sides + 2.398*i + .1
            m = .966 + .025*cos(3*a+i) + .016*sin(2*a-i)
            if near:
                m -= (.050+.018*sin(5*a)) if j%4 == 1 else 0
            else:
                m += .016
            V.append(((x,y,z),(m*cos(a),m*sin(a),0,0),shading))
            I.extend((base,base+1+j,base+1+(j+1)%sides))

    def branch(n,rings):
        prev = None
        for x,y,z,r in rings:
            if r == 0:
                # Taper to one tip inside the crown, three faces per fork.
                tip = len(V)
                V.append(((x,y,z),(0,0,1,0),(z/4.6,1,0,0)))
                for j in range(n):
                    I.extend((prev+j,prev+(j+1)%n,tip))
                return
            start = len(V)
            for j in range(n):
                a = tau*j/n
                V.append(((x+r*cos(a),y+r*sin(a),z),(cos(a),sin(a),0,0),(z/4.6,1,0,0)))
            if prev is not None:
                for j in range(n):
                    k = (j+1)%n
                    I.extend((prev+j,prev+k,start+j,start+j,prev+k,start+k))
            prev = start
    if near:
        branch(4,[(0,0,0,.36),(.01,0,1.28,.226),(.16,.09,4.6,.135)])
        branch(3,[(.04,0,1.72,.148),(-.87,.18,3.63,0)])
        branch(3,[(.07,0,2.08,.14),(.49,-.75,3.8,0)])
    else:
        branch(3,[(0,0,0,.32),(.16,.06,4.6,.155)])
    if len(I) > 3 * 100:
        raise ValueError("Broadleaf triangle budget exceeded")
    return V,I,L

def write(path,levels):
    L=levels[0][2];H=max(z+r for _,_,z,r in L);R=max(math.hypot(x,y)+r for x,y,_,r in L)
    off=24+16*len(levels);out=bytearray();tab=[]
    def pad():
        while (off+len(out))%256:out.append(0)
    b=lambda v:max(-127,min(127,round(v*127)));u=lambda v:max(0,min(255,round(v*255)))
    for V,I,_ in levels:
        pad();vo=off+len(out)
        for p,n,s in V:out.extend(struct.pack('<3f4b4B',*p,*[b(x) for x in n],*[u(x) for x in s]))
        pad();io=off+len(out);out.extend(struct.pack('<%dH'%len(I),*I));tab.append((vo,len(V),io,len(I)))
    f=struct.pack('<4sIIffI',b'IMTR',FORMAT_VERSION,len(levels),H,R,0)+b''.join(struct.pack('<4I',*t) for t in tab)+bytes(out)
    open(path,'wb').write(f);print(len(f),'bytes h %.2f r %.2f'%(H,R),[(t[1],t[3]//3) for t in tab])
write(sys.argv[1],[level(True),level(False)])
