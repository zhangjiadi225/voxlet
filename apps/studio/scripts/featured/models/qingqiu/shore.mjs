import { onBank } from '../../../../src/registries/featured/qingqiu.ts';
import { rgb, sweep, tau, tint, trs } from '../surface.mjs';

// Registration with the approved plate. Author the shoreline along the
// horizontal pixel ruler; depth and elevation below are in world units.
const X = u => onBank(u,764)[0];
const V = (y,z) => 764 - 10 * (y * Math.sin(.115) + z * Math.cos(.115));
const water = -3;
const clamp = v => Math.max(0, Math.min(1, v));
const fade = v => clamp(v) ** 2 * (3 - 2 * clamp(v));
const lerp = (a,b,t) => a + (b-a) * t;
const mix = (a,b,t) => a.map((v,i) => Math.round(lerp(v,b[i],clamp(t))));
const fleck = i => {
  const n = Math.sin(i * 435.907 + 92.42) * 8704.578;
  return n - Math.floor(n);
};
function sample(plate,u,v) {
  const i = (Math.round(v) * plate.width + Math.round(u)) * 4;
  return [plate.data[i],plate.data[i+1],plate.data[i+2]];
}

// u, near bank, far bank, crest. The near margin recedes beneath the
// guardian's chest before coming forward under the trailing paw.
const bank = [
  [22,2,2.1,-2.2], [45,-2,5,-1], [89,-4.4,8.8,-.5], [126,-5,10.5,-.45],
  [158,-7.4,11.1,-.26], [189,-4.8,12.7,-.16], [225,-6.3,16,.01],
  [266,-7.8,16.6,.07], [334,-9.2,17.8,.19], [396,-8.4,16.5,.17],
  [455,-9.6,16.1,.11], [506,-6.8,17.8,.18], [545,-5.7,14.7,.11],
  [589,-11.7,17.3,.34], [634,-11.1,18.7,.74], [708,-9.3,23.8,1.38],
  [764,-9.7,26.1,1.54], [823,-6.9,27.3,1.55], [916,-4.2,25,1.58],
  [988,-3.4,25.7,1.75], [1074,-2.9,27.8,1.96], [1144,.5,29.3,2.14],
  [1197,1.2,28.6,2.29], [1222,-3.6,25.9,1.76], [1259,-7.8,25.7,1.39],
  [1309,-9.5,23.9,1.28], [1354,-5.4,20.6,1.09], [1420,-8.9,19.2,.88],
  [1477,-9.8,18.3,.82], [1548,-8.7,20.1,.81], [1581,-5.1,17.2,.71],
  [1629,-6.4,11.7,.09], [1641,-10.3,2.3,-1.08], [1687,-11.6,.27,-1.76],
  [1728,-4,-3.88,-2.48],
];
function section(u) {
  const i = bank.findIndex(p => p[0] > u);
  if (i < 1) return;
  const [x,a,b,c]=bank[i-1], [xx,d,e,f]=bank[i];
  const t = (u-x)/(xx-x);
  return [lerp(a,d,t),lerp(b,e,t),lerp(c,f,t)];
}

// Contact lengths of the pads along a foreshortened, orthographic view.
const pads = [
  [320,-5,4.91,2.7], [419,-4,3.35,2.58], [460,5,2.82,2.54],
  [600,-8,4.82,2.87], [830,4,4.46,3.62], [1012,8,4.53,3.71], [1290,-5,4.5,3.04],
];

// Stagger the joints in the basalt. Rectangular facets meet short diagonal
// chips. Heights, bedding and light break at the same cuts, even edge-on.
function slab(x,y) {
  const gx = x / 3.39, gy = y / 2.29;
  let key, first = Infinity, next = Infinity;
  for (let b=Math.floor(gy)-1; b<=Math.floor(gy)+1; b++)
    for (let a=Math.floor(gx)-1; a<=Math.floor(gx)+1; a++) {
      const h = a*57.13+b*173.91;
      const u=Math.abs(gx-a-.1-.8*fleck(h));
      const v=Math.abs(gy-b-.18-.64*fleck(h+5.83));
      const d=Math.max(u,v)+.34*Math.min(u,v);
      if (d < first) { key=h; next=first; first=d; }
      else if (d < next) next=d;
    }
  return { key, crack:next-first };
}
function relief(u,y) {
  const bounds=section(u);
  if (!bounds) return;
  const x=X(u), {key,crack}=slab(x,y);
  const [a,b,c]=bounds;
  const near = y-a + (fleck(key+4)-.5)*1.72;
  const far = b-y + (fleck(key+5)-.5)*2.31;
  const stoneStep=near<0 && fleck(key+24)>.36 && near>-1.74*fleck(key+27);
  if ((near<0 && !stoneStep) || far<0) return;
  const pad=Math.min(...pads.map(([col,v,w,d])=>Math.hypot((u-col)/(10*w),(y-v)/d)));
  const brow=b>8 ? fade((y-8)/(b-8))*c : 0;
  const cut=crack<.044;
  const sink=(1-fade(near/6.45))*(.394+.69*fleck(61+key));
  const ledge=(fleck(key+6)-.58)*.61+brow-sink-(cut?.144:0);
  const tip=fade((u-23)/51)*fade((1727-u)/88);
  const rough=Math.round(ledge*9)*.112;
  const z=stoneStep ? water+.2+.76*fleck(42+key) : lerp(-2.61,rough,tip)*fade((pad-.93)/.396);
  return {x,y,z,key,pad,cut,near,far,stoneStep};
}

const tops = ['202c43','2d3045','172441','333142','413b50','162338'].map(rgb);
const slate = ['0b152d','172946','27344d','0b1022','213557','101c31'].map(rgb);
const pale = ['9c8596','b08c86','c5a7a0','978299','8a8e9f','927f81'].map(rgb);
function color(plate,p) {
  const {x,y,z,key,cut,near,far,pad,stoneStep}=p;
  if(stoneStep)return tint('7890a0',.51+.62*fleck(key));
  const u=887+10*x,v=V(y,z);
  const pick=Math.floor(fleck(key+21)*tops.length);
  const spark=fleck(Math.floor(x*1.95)+153.7*Math.floor(y*1.7));
  const light=.72+fleck(key+12)*.49+.26*spark;
  const edge=1-fade((near-2.72)/5.28);
  const back=1-fade((far-.84)/2.83);
  let top=mix(tops[pick],pale[pick],Math.max(edge,.44*back));
  // Only cool exposed stone carries the stratified colour of the original.
  // Warm fur and its silhouette stay off the new upper and hidden surfaces.
  if(v>771 || (u>692 && u<785) || (u>888 && u<961) || (u>1090 && u<1240) || u>1448){
    const rock=sample(plate,u,v);
    if(rock[0]<161 && rock[2]>rock[0]*.88 && rock[1]>rock[0]*.77 && rock[2]>45)
      top=mix(top,rock,.44);
  }
  const flame=Math.exp(-(((u-565)/78)**2+((y+7)/7)**2));
  top=mix(top,[249,169,66],flame*(.63+.29*edge));
  const cool=Math.exp(-(((u-502)/42)**2+((y+4)/5)**2));
  top=mix(top,[31,131,155],.49*cool);
  const body=Math.exp(-(((x+55)/15)**2+((y-1)/7)**2))
    +Math.exp(-(((x-16)/39)**2+((y-6)/8)**2))
    +Math.exp(-(((x-50)/18)**2+((y-14)/9)**2));
  const contact=clamp(1-.94*Math.exp(-.91*pad*pad)-.343*body);
  const sun=(.208+.792*contact)*light*(cut?.59:1);
  return tint(top,sun);
}

// Sample only visible top surfaces and the riser between adjacent blocks.
// These outer walls close the silhouette at low pitch and oblique yaw.
function rocks(base,plate) {
  const dx=.33, dy=.405;
  let prior=[];
  for(let j=-36;j<=77;j++) {
    const row=[];
    for(let i=0;i<=522;i++) {
      const u=19+i*10*dx,y=j*dy;
      const p=relief(u,y);
      row.push(p);
      if(p) base.dot([p.x,p.y,p.z],[0,0,1],.338,color(plate,p));
      const riser=(q,horizontal)=>{
        if(!q && !p)return;
        const reverse=(p?.z??water)<(q?.z??water);
        const high=reverse?q:p,low=reverse?p:q;
        const bottom=low?.z ?? water;
        const height=high.z-bottom;
        if(height<=.05)return;
        const wall=slate[Math.floor(fleck(high.key+41)*slate.length)];
        const n=Math.ceil(height/.264), dir=reverse?1:-1;
        const posX=X(u)-(horizontal?dx*.5:0), posY=y-(horizontal?0:dy*.5);
        const normal=horizontal?[dir,0,0]:[0,dir,0];
        const fracture=high.cut ? .62 : 1;
        const blue=(.73+.61*fleck(87*high.key)+.14*fleck(i+71*j))*fracture;
        for(let k=0;k<n;k++){
          const z=high.z-height*(k+.5)/n;
          const luster=(k===0 ? 1.42 : 1.24-.44*k/n)*(horizontal ? .54 : 1);
          const shine=low ? 0 : .84*Math.max(0,1-Math.abs(u-562)/68);
          const lip=clamp((6-high.near)/4);
          const lit=!low ? .573 : .436*lip;
          const mineral=k===0 ? mix(wall,pale[Math.floor(fleck(high.key+21)*pale.length)],lit) : wall;
          const paint=mix(mineral,[232,144,39],shine);
          base.dot([posX,posY,z],normal,horizontal?.323:.287,tint(paint,luster*blue));
        }
      };
      riser(row[i-1],true);
      riser(prior[i],false);
    }
    prior=row;
  }
}

// Specular ticks run around the foot of both water-facing cliffs.
function waterline(base) {
  for (let u=15;u<1753;u+=2.95) {
    const edge=section(u);
    if(!edge)continue;
    for(const side of [-1,1]) {
      const v=side<0?edge[0]:edge[1];
      for(let j=0;j<3;j++){
        const n=fleck(Math.floor(u*.071)+j*49);
        if(n<.47+j*.139)continue;
        const amount=side<0?1:.58;
        const color=u>488 && u<617?'d59440':n>.864?'6e98aa':'36536b';
        const y=v+side*(.45+j*1.86+.82*n);
        base.dot([X(u),y,water+.038],[0,0,1],.245,tint(color,amount));
        base.dot([X(u),y+side*.37,water],[0,0,1],.27,tint(color,.73*amount));
      }
    }
  }
}

// These strokes sit at the virtual depth of each reflection under the
// bank. A turn of the camera keeps a glint under its paw, instead of
// dragging all the reflections sideways as one flat layer.
function reflections(scene,plate) {
  const waves=Array.from({length:9},(_,k)=>{
    const layer=scene.joint('ripples_'+k,'shore');
    layer.animate(81,t=>{
      const a=t*tau;
      const x=.336*Math.sin(2*a+k*2.41)+.172*Math.sin(5*a+k*4.41);
      return trs([x,.23*Math.cos(3*a+k*2.17),.052*Math.sin(4*a+k)]);
    });
    return layer;
  });
  for(let k=0;k<22;k++){
    const row=799+k*3.95;
    const wear=1-fade((row-833)/56);
    const wave=waves[k%waves.length];
    for(let u=33;u<1731;u+=2.16) {
      const edge=section(u);
      if(!edge)continue;
      const [a]=edge;
      const seed=Math.floor(u*.056)+k*735.4;
      if(fleck(seed)<.056+.318*(1-wear))continue;
      const lens=6.7*Math.sin(k*1.62)+6*(fleck(seed-6)-.5);
      const v=row+1.12*fleck(seed+18);
      const glass=plate.cutout ? tint(sample(plate,Math.round((u+lens)/4)*4,765-2.5*(v-791)),.62)
        : sample(plate,Math.round((u+lens)/4)*4,v);
      if(Math.abs(glass[0]-2)+Math.abs(glass[1]-33)+Math.abs(glass[2]-49)<29)continue;
      const alpha=(.87+.17*fleck(seed+4))*wear;
      const color=mix([1,32,48],glass,alpha);
      const y=a-1.89+.68*Math.sin(k*.714+u*.017);
      const p=onBank(u,v,y);
      if(p[2]>water+.069)continue;
      const layers=1+Math.floor(fleck(seed+39)*3);
      for(let j=0;j<layers;j++) {
        wave.dot([p[0],p[1],p[2]-j*.159],[0,-1,.28],.183,color);
      }
    }
  }
}

// Keep a few moss ledges in the light. The red lilies occupy the longest
// unbroken sightlines at the banks, never between the two faces.
const shelves = [
  [76,.12,3.51,2.17,1.34], [107,1.1,3.8,2.17,1.68], [144,-3,2.83,1.63,.76],
  [131,7.3,4.72,1.45,1.32], [227,-4,2.19,1.33,.51], [258,-5.39,2.87,1.13,.77],
  [297,-7.02,2.24,1.18,.52], [382,-6.84,2.62,.78,.38], [462,-7.11,1.63,1.02,.65],
  [484,2,3.14,1.76,1.12], [492,-2.96,2.02,1.16,.66], [713,13.44,2.02,1.09,.89],
  [762,21.88,4.08,2.31,1.26], [771,-7,4.21,1.96,1.29], [807,-6.06,1.9,1.09,.68],
  [920,20.22,3.79,1.38,.7], [931,-.87,3.74,1.64,.89], [989,-1.6,1.95,1.26,.68],
  [1077,-.21,1.95,1.35,.61], [1114,3.59,2.78,1.38,1.21], [1165,5,4.89,2.41,1.67],
  [1157,23.69,4.09,2.98,1.12], [1237,-.09,1.32,.81,.72], [1416,-4.63,2.76,1.42,.98],
  [1444,-5.91,4.66,2,1.36], [1489,.22,2.68,1.17,.61], [1561,4.46,3.52,1.72,1.14],
  [1584,12.07,3.12,2.68,1.05], [1652,-5.99,3.07,1.82,.82], [1690,-7.75,2.72,1.35,.74],
];
function moss(base) {
  const step=.288;
  for(const [u,y,w,d,h] of shelves) {
    const shade=y>9?.61:1;
    for(let i=-Math.ceil(w/step);i<=w/step;i++)
      for(let j=-Math.ceil(d/step);j<=d/step;j++){
        const x=u+i*step*10, b=y+j*step;
        const dot=relief(x,b);
        if(!dot || dot.pad<.972)continue;
        const seed=i*57.8+j*164.7+u;
        const t=Math.hypot(i*step/w,j*step/d);
        const fringe=.26*Math.sin(i*.97+j*1.2)+.17*(fleck(seed)-.5);
        const cap=(1-t*.82+fringe)*h;
        if(cap<.03)continue;
        const n=Math.ceil(cap/.234);
        for(let k=0;k<n;k++){
          const sun=shade*(.73+.33*fleck(seed*6)+.19*(1-t));
          const c=k===n-1?(cap>.54 && fleck(seed-22)>.66?'caba22':'839017'):k===n-2?'61710b':'35440b';
          base.dot([dot.x,b,dot.z+.082+.229*k],[0,-.8,.6],step*.892,tint(c,sun));
        }
      }
  }
}

function rushes(base) {
  for (const [u,y,size] of [[73,.31,.73],[126,-.1,.54],[486,5.14,.94],[936,18.53,.74],
    [946,1.26,.582],[1153,22.75,.92],[1160,6.37,.45],[1574,8.75,.683],[1668,-5.4,.96]]) {
    const {z}=relief(u,y);
    for(let k=0;k<7;k++){
      const a=k*2.418+u,c=Math.cos(a),s=Math.sin(a);
      const length=size*(1.71+3.23*fleck(k*3+u));
      const reach=size*(1.43+2.39*fleck(k*4-u));
      const p=(r,h,w)=>[X(u)+reach*r*c,y+reach*r*s,z-.37+length*h,w*size,w*size*.47];
      sweep(base,[p(.015,0,.121),p(.21,.48,.151),p(.61,.841,.18),p(1,.97,.022)],
        (_,t,v)=>tint(t<.3?'35490e':v<0?'647522':'98a82f',(.76+.28*t)*(y>10?.66:1)),.146,[-s,c,0]);
    }
  }
}

// Spider lilies have swept-back petals and much longer, upturned stamens.
// Each umbel grows about its own offset axis and hinges at the stem base.
function lily(scene,id,u,v,foot,y,scale,phase) {
  const {z}=relief(foot,y);
  const root=[X(foot),y,z-.244];
  const head=onBank(u,v,y+.336).map((value,i)=>value-root[i]);
  const flower=scene.joint(id,'shore',root);
  const [x,b,h]=head;
  sweep(flower,[[0,0,0,.188],[x*.24,b*.38,h*.42,.157],[x*.81,b*.54,h*.77,.114],[x,b,h,.157]],
    (_,t,c)=>tint(c<0?'46580a':'85931c',.64+t*.51),.101);
  for(let j=0;j<7;j++){
    const a=j*tau/7+phase, c=Math.cos(a),s=Math.sin(a);
    const axis=[-s,c,0];
    const p=(r,t,k,w,d=w)=>[x+scale*(r*c-t*s),b+scale*(r*s+t*c),h+scale*k,w*scale,d*scale];
    const lift=.29+.841*fleck(j*29+phase);
    const bow=.89*(fleck(j*43+phase)-.38);
    sweep(flower,[p(0,0,0,.18),p(.48,0,lift*.41,.127),p(.89,0,lift,.086)],
      (_,t)=>t<.4?'812211':'eb2c15',.088,axis);
    for(const side of [-1,0,1]){
      const tip=1.78+.68*fleck(j+side*17+phase);
      const rise=lift+.583*(1-Math.abs(side));
      const shape=[p(.49,0,lift*.36,.067),p(1.13,side*.24,rise+.26,.11,.079),
        p(1.65,side*.61+.2,rise+.18,.159,.121),p(tip,side*.52+.44,rise-.59,.116,.079),
        p(tip-.39,side*.39+.84,rise-1.48-bow,.097,.067),p(tip-.71,side*.23+.9,rise-1.31-bow,.023)];
      sweep(flower,shape,(_,t,d)=>{
        const lit=t<.31?'ff693f':t<.63?'f0222c':'b70b24';
        return tint(d<-.57?'960d22':lit,.9+.17*Math.sin(4*t)+.21*d);
      },.128*scale,axis);
    }
    for(const side of [-1,1]){
      const r=2.75+1.49*fleck(phase+j+12*side), height=.74+2.46*fleck(phase+j*51+side);
      // Fine stamen stalks arc below the petals and turn up to the pollen.
      const n=Math.ceil((r+height)*scale/.086);
      for(let i=0;i<=n;i++){
        const t=i/n;
        const bend=.42+.31*fleck(j*34);
        const reach=lerp(.62,r,t*(1.58-.58*t));
        const sag=(lift-.14)*(1-t)-bend*Math.sin(t*Math.PI)+height*t**3;
        const pos=p(reach,1.16*side*t,sag,0).slice(0,3);
        const ink=i===n?'ffb338':t<.53?'b51026':'ec3033';
        flower.dot(pos,[0,-1,0],i===n?.104*scale:.068*scale,ink);
      }
    }
  }
  flower.animate(81,t=>trs([0,0,0],1,1.56*Math.sin(t*tau*2+phase)+.52*Math.sin(t*tau*5),[0,1,0]));
}

export function shore(scene,plate,art=plate) {
  const base=scene.joint('shore');
  // Lift the two ink-blue ridges directly from the approved sky. They sit
  // well behind the figures, so they move more slowly in a tracking shot.
  for(const [x0,x1,y0,y1] of [[25,445,146,436],[1552,1774,166,276]]){
    for(let x=x0;x<x1;x+=2)for(let v=y0;v<y1;v+=2){
      const ink=sample(plate,x,v);
      if(ink[0]>24||ink[1]<32||ink[1]>78||ink[2]<51||ink[2]>104)continue;
      base.dot(onBank(x,v,39),[0,-1,0],.19,tint(ink,.9));
    }
  }
  rocks(base,plate);
  waterline(base);
  reflections(scene,art);
  moss(base);
  rushes(base);
  lily(scene,'crimson',65,704,75,-.92,1,.52);
  lily(scene,'vermilion',118,737,118,-1.89,.81,2.31);
  lily(scene,'cinnabar',1677,730,1671,-5.85,1.31,4.56);
}
