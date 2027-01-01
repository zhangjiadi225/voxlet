"""Conservative geometry evidence for single-layer artwork, original pixels only."""
import numpy as np
import cv2 as cv
from ties import ties


def ornaments(rgba, jaw, sole, height, relations=None):
    top = max(0,round(jaw-.44*height))
    end = min(len(rgba),int(sole)+1)
    h,w = end-top,rgba.shape[1]
    if min(h,w) < 14 or height < 72:
        return []
    ratio = min(1,1024/max(h,w))
    H = height*ratio
    # Neutral alpha backing exposes perimeter and interior strokes equally.
    data = cv.resize(rgba[top:end],None,fx=ratio,fy=ratio,interpolation=cv.INTER_AREA)
    alpha=data[:,:,3].astype('float32')/255
    # Use the strongest channel edge even for colors of equal luminance.
    color=np.rint(data[:,:,:3]*alpha[:,:,None] + 166*(1-alpha[:,:,None])).astype('uint8')
    edges=cv.Canny(color,32,74,L2gradient=True)
    rows=[]
    contours=cv.findContours(edges,cv.RETR_LIST,cv.CHAIN_APPROX_SIMPLE)[0]
    for cnt in contours:
        area=cv.contourArea(cnt)
        if area<max(9,(.009*H)**2):
            continue
        (x,y),(a,b),angle=cv.minAreaRect(cnt)
        if b>a:
            a,b=b,a
            angle+=90
        if b<3 or y/ratio+top < jaw-.5*a/ratio or y/ratio+top>sole-.06*height:
            continue
        fill=area/(a*b)
        circular=4*np.pi*area/(cv.arcLength(cnt,True)**2)
        # Almost full rectangles are common at the centers of badges.
        # In that case require a real four-sided contour, avoiding cropped
        # or flat filled pieces with no interior pattern.
        closed = fill < .96 or (x > a/2 and x < w*ratio-a/2 and y > a/2 and y < h*ratio-a/2 and
                                len(cv.approxPolyDP(cnt, .035*cv.arcLength(cnt,True), True)) == 4)
        compact=a<.135*H and a/b<1.65 and circular>.62 and fill>.57 and closed
        line=.145*H<a<.46*H and 1.95<a/b<10 and b>.014*H and fill>.57
        if not (compact or line):continue
        if cv.contourArea(cv.convexHull(cnt))>1.17*area:continue
        rows.append(dict(center=[(x+.5)/ratio,top+(y+.5)/ratio],
                         size=[a/ratio,b/ratio],angle=np.deg2rad(angle).item(),long=line,
                         confidence=float(circular if compact else fill)))
    selected=[]
    for item in sorted(rows,key=lambda r:-r['size'][0]*r['confidence']):
        x,y=item['center']
        if any(np.hypot(x-r['center'][0],y-r['center'][1]) < .4*min(r['size'])
               for r in selected):
            continue
        selected.append(item)
        if len(selected)>=24:
            break
    if relations is not None:
        relations.extend(ties(selected,contours,color,alpha,top,ratio,jaw,sole,height))
    return selected
