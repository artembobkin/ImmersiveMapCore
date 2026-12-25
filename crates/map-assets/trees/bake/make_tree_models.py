#!/usr/bin/env python3
# Copyright (c) 2025-2026 Artem Bobkin.
# SPDX-License-Identifier: MIT
"""Writes the palm, the conifer, the umbrella pine and the acacia in the format
of ../README.md. Usage: make_tree_models.py OUTPUT_DIRECTORY. Needs nothing but
Python. The README's sizes and digests, and the crate's test, change with a
model."""
from math import sin, cos, tau, sqrt, pi, atan2, radians, hypot
from pathlib import Path
from struct import pack
import sys

# The version of ../README.md, which the engines' readers check.
FORMAT_VERSION = 2

class Mesh:
    def __init__(self):
        self.vertices = []
        self.indices = []

    def vertex(self, xyz, normal, height, wood=False, uv=(0,0), textured=False):
        return self.packed_vertex(xyz, (*normal, textured), (height, wood, *uv))

    def packed_vertex(self, xyz, normal, shading):
        i = len(self.vertices)
        snorm = lambda x: max(-127,min(127,round(127*x)))
        unorm = lambda x: max(0,min(255,round(255*x)))
        self.vertices.append(pack('<3f4b4B', *xyz, *map(snorm, normal), *map(unorm, shading)))
        return i

    def branch(self, n, rings):
        prev = None
        for x,y,z,r in rings:
            i = len(self.vertices)
            if not r:
                self.vertex((x,y,z), (0,0,1), 1, True)
                for j in range(n):
                    self.indices.extend([prev+j,prev+(j+1)%n,i])
                return
            for j in range(n):
                a = tau*j/n + .4
                self.vertex((x+r*cos(a),y+r*sin(a),z), (cos(a),sin(a),0), z/rings[-1][2], True)
                if prev is not None:
                    k = (j+1)%n
                    self.indices.extend([prev+j,prev+k,i+j,i+j,prev+k,i+k])
            prev = i

    def fan(self, centre, n):
        for j in range(n):
            self.indices.extend([centre,centre+1+j,centre+1+(j+1)%n])

    def caps(self, layout, aspect, sides, near):
        # A single vertical gradient from underside to top spans every cap.
        low = min(z-r*aspect for x,y,z,r in layout)
        high = max(z+r*aspect for x,y,z,r in layout)
        for i,((x,y,z,r),n) in enumerate(zip(layout,sides)):
            def point(u,v):
                return self.vertex((x,y,z),(u,v,1-aspect),(z-low)/(high-low),
                                   uv=(r/4,r*aspect/(high-low)))
            centre = point(0,0)
            for j in range(n):
                a = tau*j/n + 2.398*i + .16
                m = .973 + .018*cos(3*a+i) + .013*sin(2*a-i)
                if near:
                    m -= .072 if j%4==2 else 0
                else:
                    m += .023
                point(m*cos(a),m*sin(a))
            self.fan(centre,n)

def umbrella_pine(near):
    # A high parasol on a long trunk. A lower shelf with an asymmetric dome.
    m = Mesh()
    layout = [(-.24,.1,7.74,2.67), (1.60,.61,7.31,1.93),(.12,1.82,7.38,1.56),
              (-1.41,-.56,7.32,2.11),(.82,-1.28,7.24,1.95)]
    m.caps(layout,1.21/2.67,[18,15,12,16,15] if near else [7,6,5,6,6],near)
    if near:
        m.branch(4,[(0,0,0,.27),(-.09,.04,4.48,.17),(.07,.12,7.55,.094)])
        m.branch(4,[(-.09,.04,4.12,.133),(-1.65,.25,7.15,0)])
        m.branch(4,[(-.075,.04,4.53,.135),(1.27,-.96,7.06,0)])
    else:
        m.branch(3,[(0,0,0,.28),(.03,.13,7.55,.135)])
    return m

def acacia_limb(m,n,*rings):
    # A ring follows the local axis, including where a bough bends sideways.
    for i,(x,y,z,r) in enumerate(rings):
        a=rings[max(i-1,0)]
        b=rings[min(i+1,len(rings)-1)]
        axis = [b[j]-a[j] for j in range(3)]
        length = hypot(*axis)
        ax,ay,az = (v/length for v in axis)
        if z==0: ax,ay,az=0,0,1
        start=len(m.vertices)
        for j in range(n):
            t=tau*j/n+.47
            dx,dy=cos(t),sin(t)
            d=dx*ax+dy*ay
            normal=(dx-ax*d/(1+az),dy-ay*d/(1+az),-d)
            place=tuple(p+r*q for p,q in zip((x,y,z),normal))
            # TreeModelContents reserves positive normal.w below 127 for branches.
            # The outline has a minimum angular radius of 0.84 mrad. Cap it at
            # 43 cm in model space. In the sprite, keep 4.8% of the tree height.
            m.packed_vertex(place, (*normal, 84/127), (.94-z*.082, 48/255, 43/255, r))
            if i:
                k=(j+1)%n
                m.indices.extend([start-n+j,start-n+k,start+j,start+j,start-n+k,start+k])

def acacia_crown(m,layout,sides,aspect,near):
    lo=min(z-aspect*r for x,y,z,r in layout)
    hi=max(z+aspect*r for x,y,z,r in layout)
    for i,((x,y,z,r),count) in enumerate(zip(layout,sides)):
        def at(u,v):
            return m.vertex((x,y,z),(u,v,1-aspect),(z-lo)/(hi-lo),uv=(r/4,r*aspect/(hi-lo)))
        centre=at(0,0)
        for k in range(count):
            a=tau*k/count+i*2.28+.11
            radial=.981+.017*cos(3*a+i)+.015*sin(2*a-i) if near else 1.014
            if near and k%4==2: radial-=.046
            at(cos(a)*radial,sin(a)*radial)
        m.fan(centre,count)

def acacia(near):
    m=Mesh()
    # The low outer sprays tuck into the broad central crown.
    tops=[(-.30,.04,5.53,2.34),(1.26,.87,5.23,1.96),(-2.29,.38,5.06,1.77),
          (-.28,-1.40,5.19,1.63),(2.21,-.65,4.87,1.87),(-1.06,1.68,5.19,1.50)]
    if near:
        acacia_crown(m,tops,[13,10,10,8,9,8],.312,near)
        acacia_limb(m,3,(0,0,0,.402),(-.37,-.063,1.85,.304),(.13,.08,3.29,.219),(-.48,.12,5.39,.129))
        acacia_limb(m,3,(-.33,-.053,1.84,.243),(-1.14,.05,3.69,.163),(-2.44,.28,5.01,.123))
        acacia_limb(m,3,(-.15,.02,2.52,.211),(1.22,-.34,3.52,.16),(2.26,-.57,4.87,.113))
    else:
        acacia_crown(m,[(-.53,.06,5.44,2.51),(1.31,.55,5.18,2.1),(-2.26,.29,5.08,1.8),(2.22,-.57,4.89,1.98)],
              [9,8,7,7],.32,near)
        acacia_limb(m,3,(0,0,0,.39),(-.24,0,2.24,.29),(-.52,.13,5.35,.22))
        acacia_limb(m,3,(-.24,0,2.23,.239),(2.23,-.58,4.87,.186))
    return m

def conifer(near):
    m = Mesh()
    m.branch(5 if near else 3,[(0,0,0,.23),(.0,.0,2.3,.135)])
    # Each whorl has a continuous folded rim, long boughs alternating with
    # shorter ones. Its brush radiates outwards from the growing tip.
    rows = [(2.0,1.12,4.28),(1.80,2.47,5.76),(1.52,3.87,7.05),
            (1.17,5.25,8.13),(.82,6.57,9.0)]
    if not near:
        rows = [(2.,1.10,4.44),(1.75,2.84,6.38),(1.35,4.61,7.77),(.86,6.34,9.)]
    for k,((r,z,tip),n) in enumerate(zip(rows,[22,20,18,16,14] if near else [8,7,6,5])):
        phase = 2.33*k+.25
        def point(x,y,h,normal,tint):
            return m.vertex((x,y,h),normal,tint,uv=(.5+.489*x/r,.5+.489*y/r),textured=True)
        centre = point(.06*cos(phase),.05*sin(phase),tip,(0,0,1),min(1,.52+.135*k))
        for j in range(n):
            a = tau*j/n + phase + .039*sin(j*1.72+k)
            short = j%2 if near else 0
            dist = r*(.975+.025*cos(3*a-k) - short*(.156+.065*sin(4*a))) if near else r*(.95+.047*sin(3*a))
            h = z+r*(.11*sin(4*a+1.3*k)+.05*cos(3*a)+short*.175)
            light = .11+.48*k/(len(rows)-1)+.065*sin(5*a)-.085*short
            nz = (.51-.037*k)-.18*short
            ang = a+.19*cos(4*a)
            point(dist*cos(a),dist*sin(a),h,(cos(ang)*sqrt(1-nz*nz),sin(ang)*sqrt(1-nz*nz),nz),light)
        m.fan(centre,n)
    return m

def palm(near):
    m = Mesh()
    # The rings of the brush cover the full stem before it is tucked into the crown.
    rings = [(0,0,0,.362),(.34,-.02,1.68,.256),(.703,-.058,4.13,.219),(.69,.01,7.12,.202)]
    if not near:
        rings = [rings[0], rings[-1]]
    for i,(x,y,z,r) in enumerate(rings):
        start = len(m.vertices)
        height = min(z, 6.30)
        for j in range(3):
            a = tau*j/3 + .4
            m.vertex((x+r*cos(a),y+r*sin(a),height),(cos(a),sin(a),0),
                     .64-.22*z/7,True,uv=(.0625,.03+.93*z/7),textured=True)
            if i:
                k=(j+1)%3
                m.indices.extend([start-3+j,start-3+k,start+j,start+j,start-3+k,start+k])

    # The two upper sprays are at the back of the crown.
    # Control point, tip, half width, top angle, reach, tone, depth.
    shapes=[
        (-1.46,2.53,-2.24,1.23,.413,134,2.72,.55,.15),
        ( 1.16,2.72, 2.17,.93,.458, 58,2.88,.53,.21),
        (-2.37,1.96,-3.14,-.64,.546,174,3.16,.39,.32),
        ( 2.51,1.73, 3.21,-.92,.484, 17,3.18,.41,.44),
        (-2.09,1.26,-2.36,-1.66,.536,211,3.14,.344,.54),
        ( 2.08,.83,1.78,-1.91,.566,-32,3.11,.30,.64),
        ( .24,2.26,-.48,2.15,.401,97,2.11,.61,.26),
        (-1.61,.52,-.68,-2.19,.641,249,2.68,.286,.78),
        ( 1.17,.07,.64,-1.92,.536,-74,2.32,.34,.88),
    ]
    for i,(cx,cy,ex,ey,width,theta,reach,tone,order) in enumerate(shapes):
        angle=radians(theta)
        c,s=cos(angle),sin(angle)
        def vertex(t,k):
            # The two silhouettes share the painted vein and all its side branches.
            d=sin(pi*t)**.835
            q=width*k*d
            u=t*(1-t)
            x,y=2*u*cx+t*t*ex,2*u*cy+t*t*ey
            dx,dy=cx*(1-2*t)+t*ex,cy*(1-2*t)+t*ey
            a=atan2(dy,dx)
            x-=(q+.041*k)*sin(a)
            y+=(q+.041*k)*cos(a)
            # The soft root of each spray overlaps the stem.
            x-=.19*(1-t)**2*cos(a)
            y-=.19*(1-t)**2*sin(a)
            along=reach*t-.21*(1-t)**2
            across=(q*1.46+u*(1.47 if i%3==0 else -.71))
            X,Y=along*c-across*s, along*s+across*c
            light=tone+.216*d-.166*t-.074*k-.27*(1-t)**3
            uv=(.5625+.409*k*d**.6,.03+.94*t)
            # Signed normal bytes encode the side outline, gradient and depth.
            # Unsigned shading bytes encode the top outline and brush coordinates.
            return m.packed_vertex((.69, .01, 6.45),
                                   (x / 3.35, y / 2.40, light, -order),
                                   (.5 + .5 * X / 3.35, .5 + .5 * Y / 3.35, *uv))
        first=vertex(0,0)
        steps = ([.235,.51,.791] if i in (6,8) else [.16,.34,.53,.723,.875]) if near else [.29,.71]
        for j,t in enumerate(steps):
            R,L=vertex(t,-1),vertex(t,1)
            if not j:
                m.indices.extend([first,R,L])
            else:
                m.indices.extend([pR,R,pL,pL,R,L])
            pR,pL=R,L
        m.indices.extend([pR,vertex(1,0),pL])
    return m

def write(path, build, height, radius):
    data = bytearray(56)
    data[:24] = pack('<4sIIffI',b'IMTR',FORMAT_VERSION,2,height,radius,0)
    counts = []
    for idx,near in enumerate([True,False]):
        m = build(near)
        data += bytes(-len(data)%256)
        vo = len(data)
        data += b''.join(m.vertices)
        data += bytes(-len(data)%256)
        io = len(data)
        data += pack('<%dH'%len(m.indices),*m.indices)
        data[24+idx*16:40+idx*16] = pack('<4I',vo,len(m.vertices),io,len(m.indices))
        counts.append(len(m.indices)//3)
        if counts[-1] > (100 if near else 51):
            raise ValueError('Triangle budget exceeded')
    path.write_bytes(data)
    print(path.name,counts,len(data),'bytes')

if __name__ == '__main__':
    dest = Path(sys.argv[1])
    dest.mkdir(exist_ok=True,parents=True)
    for build,h,r in [(umbrella_pine,8.95,3.648873805999756),(acacia,6.26,4.18),
                      (conifer,9.,2.),(palm,8.84,4.34)]:
        write(dest/('tree_'+build.__name__+'.immtree'),build,h,r)
