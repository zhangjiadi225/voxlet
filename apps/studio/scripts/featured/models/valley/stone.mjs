import { tau, tint } from '../surface.mjs';

export const drift = (x,y) => .46*Math.cos(1.7*x-y*.71) + .29*Math.sin(1.2*x+2.19*y) + .25*Math.sin(3.64*x+y*.7);
export const clamp = v => Math.min(1,Math.max(0,v));
export const lerp = (a,b,t) => a+(b-a)*t;
export const smooth = x => clamp(x)**2*(3-2*clamp(x));
export const noise = i => {
  const k = Math.sin(i*91.425+35.72)*43587.466;
  return k-Math.floor(k);
};
export const unit = (x,y,z) => {
  const m=Math.hypot(x,y,z)||1;
  return [x/m,y/m,z/m];
};

// Sweep a lamina between two hand-cut sections. Point spacing responds to
// shear and taper, so the undercuts also stay closed at a glancing angle.
export function panel(joint,a,b,c,d,step,color) {
  const dist=(p,q)=>Math.hypot(p[0]-q[0],p[1]-q[1],p[2]-q[2]);
  const mix=(p,q,t)=>p.map((v,i)=>lerp(v,q[i],t));
  const m=Math.max(1,Math.ceil(Math.max(dist(a,c),dist(b,d))/step));
  const ab=b.map((x,i)=>x-a[i]), ac=c.map((x,i)=>x-a[i]);
  const normal=unit(ab[1]*ac[2]-ab[2]*ac[1],ab[2]*ac[0]-ab[0]*ac[2],ab[0]*ac[1]-ab[1]*ac[0]);
  for(let r=0;r<m;r++) {
    const v=(r+.5)/m;
    const left=mix(a,c,v),right=mix(b,d,v);
    const n=Math.max(1,Math.ceil(dist(left,right)/step));
    for(let k=0;k<n;k++) {
      const u=(k+.5)/n;
      const p=mix(left,right,u);
      joint.dot(p,normal,step*.95,typeof color==='function'?color(u,v,p):color);
    }
  }
}

// The strata lean in alternating directions like broken slate. The same
// cut is used for distant pinnacles and small stepping stones at the ford.
export function crag(joint,x,y,bottom,top,rx,ry,seed,cap='579178',lean=0) {
  const step=Math.min(.26,.082+Math.max(rx,ry)*.096);
  const sides=rx<.72 ? 6 : 9;
  const section=(k,f,r)=>{
    const i=k%sides;
    const a=tau*(i+.16*noise(seed+i))/sides+seed;
    const wave=(.78+.3*noise(i*19+seed))*r;
    return [x+rx*(wave*Math.cos(a)+f*lean),y+ry*wave*Math.sin(a),
      lerp(bottom,top,f)+Math.min(.275,.121*(top-bottom))*Math.sin(2*a+.143*seed)];
  };
  const stops=top-bottom>2.3 ? [[0,1.14],[.48,1.03],[.9,.897],[1,.741]] : [[0,1.13],[.71,1],[1,.784]];
  for(let k=0;k<sides;k++) {
    const wall=noise(k*6.9+seed)>.5?'245464':'27485c';
    const facet=.7+.56*noise(k*1.263+seed);
    for(let j=1;j<stops.length;j++) {
      const [a,ra]=stops[j-1], [b,rb]=stops[j];
      panel(joint,section(k,a,ra),section(k+1,a,ra),section(k,b,rb),section(k+1,b,rb),step,(u,v,p)=>{
        const h=lerp(a,b,v);
        const shade=.71+.36*h+.17*Math.sin(u*8+seed)+.068*drift(p[1],p[2]);
        const seam=Math.cos(p[2]*3+p[0]*.87+p[1]*.63);
        const moss=h>.85+.102*Math.cos(u*6+seed);
        return tint(moss?cap:seam>.969?'46787a':wall,facet*shade);
      });
    }
    const center=[x+rx*lean,y,top];
    panel(joint,section(k,1,stops.at(-1)[1]),section(k+1,1,stops.at(-1)[1]),center,center,step,
      tint(cap,.83+.22*noise(seed+k)));
  }
}
