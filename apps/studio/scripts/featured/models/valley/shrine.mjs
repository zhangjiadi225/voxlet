import { bead, sweep } from '../surface.mjs';
import { lerp, noise, panel } from './stone.mjs';

const stone='567074', ochre='db9a46', vermilion='9f3a26', beam='522528';

// Eaves lift first along the hip, then curl up at each of the four corners.
function eaves(base,x,y,z,wide,depth,rise) {
  const at=(i,k,r)=>{
    const f=1-.926*r;
    const curl=(.52+.15*r)*Math.max(Math.abs(i*k)**4-.08,0);
    return [x+wide*f*i,y+depth*f*k,z+rise*(r**1.66+curl*(1-r)**2+.06*(i*i+k*k))];
  };
  const edge=Array.from({length:17},(_,j)=>(j-8)/8);
  const outline=[...edge.slice(1).map(i=>[i,-1]),...edge.slice(1).map(i=>[1,i]),
    ...edge.slice(1).map(i=>[-i,1]),...edge.slice(1).map(i=>[-1,-i])];
  const breaks=[0,.27,.57,.8,1];
  for(let n=0;n<outline.length;n++){
    const a=outline[n],b=outline[(n+1)%outline.length];
    const p=at(...a,0),q=at(...b,0);
    for(let j=1;j<breaks.length;j++) {
      const t=breaks[j-1],s=breaks[j];
      panel(base,at(...a,t),at(...b,t),at(...a,s),at(...b,s),.115,n%2?'214858':'0c2c45');
    }
    panel(base,p,q,[p[0],p[1],p[2]-.112],[q[0],q[1],q[2]-.112],.084,'9f5a32');
    if(n%16===15) {
      sweep(base,breaks.map(r=>[...at(...a,r),.087]),'7a9a83',.096);
      bead(base,p,.104,ochre,.14);
    }
  }
}

function sanctuary(base) {
  const x=-4.28,y=5.11,z=5.52;
  // Stone foundation on the saddle, with steep corbels under the overhang.
  base.box([x,y,z-.79],[3.02,2.39,1.47],'34495b',.235);
  base.box([x,y,z-.151],[3.41,2.78,.26],stone,.184);
  for(const i of [-1,1])for(const k of [-1,1]){
    const foot=[x+i*1.16,y+k*.83];
    base.box([...foot,z+.11],[.36,.36,.31],stone,.139);
    base.box([...foot,z+.96],[.194,.194,1.78],vermilion,.099);
    base.box([...foot,z+1.61],[.27,.27,.19],ochre,.12);
    base.box([...foot,z+1.77],[.49,.47,.22],beam,.122);
    base.box([...foot,z+1.94],[.67,.65,.13],vermilion,.124);
    base.lathe([x+i*1.65,y+k*1.22,z+1.77],
      [[.044,-.39],[.066,-.28],[.159,-.2],[.201,0],[.159,.22],[.04,.32]],'ff7728',.092,.63);
  }
  for(const k of [-1,1]){
    base.box([x,y+k*.83,z+1.96],[3.56,.23,.21],vermilion,.118);
    base.box([x+1.16*k,y,z+1.96],[.23,2.28,.21],vermilion,.115);
    base.box([x+.95*k,y,z+.91],[.14,1.44,1.64],beam,.16);
    base.box([x+.95*k,y,z+1.13],[.16,1.04,.78],'ffd585',.124,.25);
    for(let j=-2;j<=2;j++)base.box([x+1.054*k,y+.2*j,z+1.13],[.056,.046,.87],beam,.124);
  }
  base.lathe([x,y,z+1.95],[[.292,-.92],[.27,-.85],[.413,-.83],[.32,-.72],[.28,-.26],[.07,-.11],[.043,.12]],'b5844a',.111,.06);
  base.box([x,y,z+2.06],[3.09,2.25,.26],'34273a',.141);
  eaves(base,x,y,z+2.13,2.38,1.89,1.39);
  const crown=z+3.53;
  base.lathe([x,y,crown],[[.35,-.26],[.28,-.08],[.13,.03],[.14,.31],[.04,.38],[.025,.81]],ochre,.108);
  bead(base,[x,y,crown+.39],.172,'ffcb5e',.25);
  for(let j=0;j<15;j++) {
    const t=j/14;
    const px=-3.5-.76*t+.135*Math.sin(4*t),py=.41+3.67*t;
    const z=lerp(2.27,5.44,t);
    base.box([px,py,z-.176],[1.24+.14*noise(j*11),.437,.431],j%3===1?'527173':'6c8580',.145,0,9+5*noise(j));
  }
}

function lantern(base,x,y,h,s) {
  const cube=(w,d,a,z,c,emission=0)=>base.box([x,y,h+z*s],[w*s,d*s,a*s],c,.118*s,emission);
  cube(.58,.55,.36,.05,stone);
  cube(.27,.26,.68,.51,'344d5d');
  cube(.48,.5,.134,.81,stone);
  cube(.31,.31,.403,1.06,'ffbf47',.82);
  cube(.65,.62,.132,1.29,'2e414f');
  cube(.39,.39,.145,1.38,stone);
  bead(base,[x,y,h+1.51*s],.103*s,ochre);
}

function crossing(base) {
  const arc=t=>[5.16+2.31*t,-3.83+.86*t,1.54+.11*t-.391*t*t];
  const sections=Array.from({length:13},(_,i)=>i/6-1);
  for(const [i,t] of sections.entries()){
    const [x,y,z]=arc(t);
    base.box([x,y,z],[.432,1.294,.213],i%3?'785040':'795b44',.135,0,20.42);
  }
  for(const side of [-1,1]){
    const rail=(t,h,r)=>{
      const [x,y,z]=arc(t);
      return [x-.213*side,y+.57*side,z+h,r];
    };
    sweep(base,sections.map(t=>rail(t,-.088,.136)),beam,.139);
    sweep(base,sections.map(t=>rail(t,.515,.061)),vermilion,.086);
    for(let i=-3;i<=3;i++) {
      const [x,y,z]=rail(i/3,0);
      base.box([x,y,z+.245],[.125,.122,.85],vermilion,.102,0,20.42);
      bead(base,[x,y,z+.68],.095,ochre,.08);
      if(Math.abs(i)===3)base.box([x,y,z-.378],[.416,.447,1.29],stone,.191,0,20.42);
    }
  }
}

export function shrine(base,land) {
  sanctuary(base);
  crossing(base);
  for(const [x,y,s] of [[-4.94,2.81,.92],[-2.34,.16,.71],[-7.66,-4.76,.78],[1.93,-4.49,.76],
    [8.54,-2.14,.84],[13.93,-3.43,.93],[-12.25,-3.56,.69]]) {
    lantern(base,x,y,land(x,y).h-.085,s);
  }
}
