"""Soft relationships between compact repeated details and narrow transverse strips."""
import cv2 as cv
import numpy as np


def ties(fields, contours, color, alpha, top, ratio, jaw, sole, height):
    # Compare the source colors where compact detail was seen. In particular,
    # do not use labels such as 'button' or rely on any character palette.
    dots=[]
    for r in fields:
        x,y=r["center"]
        a,b=r["size"]
        if (r["long"] or r["confidence"]<.78 or a>.09*height or
                y-b/2<jaw or y+b/2>sole-.06*height):
            continue
        i,j=int(x*ratio),int((y-top)*ratio)
        if not (1<=i<len(color[0])-1 and 1<=j<len(color)-1 and alpha[j,i]>.75):
            continue
        tone=np.median(color[j-1:j+2,i-1:i+2],axis=(0,1))
        dots.append((r["center"],a,b,tone))
    possible=[]
    for i,(p,a,b,c) in enumerate(dots):
        for j,(q,u,v,w) in enumerate(dots):
            if (i==j or max(a,u)>1.3*min(a,u) or max(b,v)>1.3*min(b,v)
                    or np.max(abs(c-w))>40):
                continue
            d=[q[0]-p[0],q[1]-p[1]]
            axis=int(abs(d[0])>abs(d[1]))
            span=d[1-axis]
            if (1.4*max(a,u)<span<.34*height and
                    abs(d[axis])<=min(.6*max(a,u),.21*span,.024*height)):
                # Avoid binding disconnected pieces across a transparent gap.
                cols=np.linspace(p[0]*ratio,q[0]*ratio,13).astype(int)
                rows=np.linspace((p[1]-top)*ratio,(q[1]-top)*ratio,13).astype(int)
                if np.min(alpha[rows,cols])>.75:
                    possible.append((span,axis,i,j))
    found=[]
    used=set()
    for span,axis,i,j in sorted(possible):
        if (axis,i,1) in used or (axis,j,-1) in used:
            continue
        used.update([(axis,i,1),(axis,j,-1)])
        found.append(dict(kind="pair",points=[dots[i][0],dots[j][0]]))

    # A filled, mostly horizontal strip. Test both edges in the source frame.
    # Preserve original slope and curvature rather than forcing a flat belt.
    bands=[]
    H=height*ratio
    for cnt in contours:
        x,y,w,h=cv.boundingRect(cnt)
        if (not .105*H<w<.38*H or h<3 or w<5.5*h or cv.contourArea(cnt)<.4*w*h
                or (y/ratio+top)<jaw or ((y+h)/ratio+top)>sole-.065*height):
            continue
        if np.count_nonzero(alpha[y:y+h,x:x+w]>.75)<.8*w*h:
            continue
        bands.append((w,x,y,h))
    for w,x,y,h in sorted(bands,reverse=True):
        q=[(x+.5*w)/ratio,top+(y+.5*h)/ratio]
        if any(t["kind"]=="band" and abs(t["points"][0][1]-q[1])<h/ratio and
               abs(t["points"][0][0]-q[0])<.45*w/ratio for t in found):
            continue
        points=[q]+[[(x+s*w)/ratio,top+(y+t*h)/ratio] for s in (.08,.3,.5,.7,.92) for t in (.2,.8)]
        found.append(dict(kind="band",points=points))
    return found[:12]
