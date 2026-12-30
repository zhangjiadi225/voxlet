import { plate } from '../../images.mjs';
import { tau, tint, trs } from '../surface.mjs';

// Drawing coordinates are on the 1024 × 1536 master. Hip, knee, ankle,
// then the lower convex outline of each boot, in heel-to-toe order.
const unit=9.6/1396;
const speed=9.4;
const turn=Math.PI/180;
const toe=[246,1420];
function flexToe([u,v]) {
  const c=Math.cos(15*turn),s=Math.sin(15*turn);
  return [toe[0]+(u-toe[0])*c-(v-toe[1])*s,toe[1]+(u-toe[0])*s+(v-toe[1])*c];
}
const legs=[
  {side:'near', knee:[628,964],ankle:[704,1284],tilt:0, depth:-.33, sole:[[637,1420],[820,1420],[867,1416],[897,1407]]},
  {side:'far', knee:[344,963],ankle:[207,1258],tilt:15, depth:.33, sole:[[102,1367],[166,1396],flexToe([230,1416]),flexToe([246,1420]),flexToe([319,1418])]},
];
const frac=x=>x-Math.floor(x);
const smooth=x=>x<0?0:x>1?1:x*x*(3-2*x);
const lerp=(a,b,w)=>a+(b-a)*w;

// Rolling without slip: the ankle advances by the integral of the
// support height over the change in sole angle. The two boot drawings
// have different resting pitches, so retain their own contact hulls.
function roll(leg,deg){
  const [a,b]=leg.ankle;
  const height=theta=>{
    const r=(theta-leg.tilt)*turn;
    return Math.max(...leg.sole.map(([u,v])=>(v-b)*Math.cos(r)+(u-a)*Math.sin(r)))*unit;
  };
  let shift=0;
  for(let i=0;i<12;i++)shift+=height((i+.5)*deg/12);
  return [shift*deg*turn/12,height(deg)];
}
function pitch(p) {
  return -7*(1-smooth(p/.08))+44*smooth((p-.365)/.27)-55*smooth((p-.63)/.3)+4*smooth((p-.93)/.07);
}
function stance(leg,p) {
  const tilt=pitch(p);
  const [x,h]=roll(leg,tilt);
  return [2.076-speed*p+x,h,tilt];
}
function foot(leg,p){
  if(p<=.544)return stance(leg,p);
  const [x0]=stance(leg,.544), [x1]=stance(leg,0), t=(p-.544)/.456;
  const tilt=pitch(p);
  // Carry the velocity at toe-off forward and match the next heel strike.
  const leave=(x0-stance(leg,.543)[0])/.001;
  const x=lerp(x0,x1,smooth(t))+.456*t*(1-t)*(leave*(1-t)+speed*t)/(1+11*t*(1-t));
  const [,contact]=roll(leg,tilt);
  const z=contact+.33*Math.sin(Math.PI*t)**2;
  return [x,z,tilt];
}
function hip(t){
  return 5.363-.216*Math.cos(tau*2*t)+.034*Math.sin(tau*2*t);
}
// Resolve the forward-bending knee from the hip and planted ankle. Each
// child receives only the residual rotation after its parent's turn.
function angles(leg,t) {
  const [kx,ky]=leg.knee, [ax,ay]=leg.ankle;
  const l1=unit*Math.hypot(kx-484,ky-640),l2=unit*Math.hypot(ax-kx,ay-ky);
  const [x,z,r]=foot(leg,t),h=hip(t)-z;
  const d=Math.hypot(x,h),f=Math.atan2(x,h)/turn;
  const a=f+Math.acos(Math.min(1,(d*d+l1*l1-l2*l2)/(2*d*l1)))/turn;
  const b=f-Math.acos(Math.min(1,(d*d+l2*l2-l1*l1)/(2*d*l2)))/turn;
  const thigh=Math.atan2(kx-484,ky-640)/turn-a;
  const shin=Math.atan2(ax-kx,ay-ky)/turn-b;
  return [thigh,shin-thigh,r-leg.tilt-shin];
}

const axis=[0,1,0];
const pivot=[484,640,0];
const local=([x,y,z],[u,v,w])=>[(x-u)*unit,z-w,(v-y)*unit];
const beat=(t,c,w)=>Math.exp(-(((t-c)/w)**2));

// Build stepped front and rear skins from each traced panel, with real
// thickness across its silhouette. A few hidden panels need dark lining
// under the moving straps, knees and arm. Visible ink always wins.
function tailor(scene) {
  const {width,height,data}=plate('drifter');
  if(width!==1024 || height!==1536) throw Error('Drifter drawing registration changed');
  const sky=new Uint8Array(width*height), used=new Uint8Array(sky.length);
  const queue=new Int32Array(sky.length);
  let end=0;
  function visit(p) {
    if(p<0 || p>=sky.length || sky[p]) return;
    if(data[4*p]>9 || Math.abs(data[4*p+1]-23)>9 || Math.abs(data[4*p+2]-38)>10) return;
    queue[end++]=p;
    sky[p]=1;
  }
  visit(0);
  for(let i=0;i<end;i++){
    const p=queue[i];
    visit(p-1); visit(p+1); visit(p-width); visit(p+width);
  }

  function panel(part,edge,radius,step=3,lining,detail) {
    const extra=typeof lining==='function';
    const xs=edge.filter((_,i)=>i%2===0), ys=edge.filter((_,i)=>i%2===1);
    const left=Math.min(...xs)-1, top=Math.min(...ys)-1;
    const stride=Math.max(...xs)-left+2, rows=Math.max(...ys)-top+2;
    const inside=new Uint16Array(stride*rows);
    const face=new Uint8Array(inside.length);
    for(let row=1;row<rows-1;row++){
      const y=top+row;
      const cuts=[];
      for(let i=0,j=xs.length-1;i<xs.length;j=i++){
        if((ys[i]>y)!==(ys[j]>y)) cuts.push(Math.ceil(xs[i]+(y-ys[i])*(xs[j]-xs[i])/(ys[j]-ys[i])));
      }
      cuts.sort((a,b)=>a-b);
      for(let i=0;i<cuts.length;i+=2) for(let x=cuts[i];x<cuts[i+1];x++){
        const p=x+width*y,k=x-left+stride*row;
        if(!extra && (sky[p] || (used[p] && !lining))) continue;
        face[k]=extra?3:used[p]?2:1;
        if(!extra) used[p]=1;
        inside[k]=2048;
      }
    }
    for(const dir of [1,-1]) {
      for(let i=dir>0?stride:inside.length-stride-1;i>=stride && i<inside.length-stride;i+=dir){
        if(inside[i]) inside[i]=Math.min(inside[i],1+Math.min(inside[i-dir],inside[i-dir*stride]));
      }
    }
    const gap=unit*step;
    for(let y=1;y<rows;y+=step)for(let x=1;x<stride;x+=step){
      const k=x+y*stride;
      if(!face[k]) continue;
      const u=x+left,v=y+top,p=4*(u+width*v);
      const color=extra?lining(u,v):face[k]===2?lining:[data[p],data[p+1],data[p+2]];
      const depth=radius*(1-Math.exp(-unit*inside[k]/radius));
      const rise=Math.round(depth/gap)*gap;
      const [dx,,dz]=local([u,v,0],part.at);
      const push=extra ? .18-rise*.28 : face[k]===2 ? .22-rise*.29 : -rise;
      const point=[dx,push,dz];
      if(detail?.(u,v,point,color,gap)) continue;
      part.dot(point,[0,-1,0],gap*.96,color);
      if(face[k]===1 && rise>gap*2.1 && (x-1)%(3*step)===0 && (y-1)%(3*step)===0) {
        part.dot([dx,.72*rise,dz],[0,1,0],gap*2.79,tint(color,.61));
      }
    }
  }

  function bone(id,parent,at) {
    const key='messenger_'+id;
    const node=scene.joint(key,parent.key,local(at,parent.at));
    node.dot([0,0,0],[0,-1,0],.0001,'161327');
    return {...node,at};
  }
  function flex(part,start,tip) {
    scene.source.representations.solid.nodes[part.key].binding={
      kind:'blend',start:local(start,part.at),end:local(tip,part.at),
    };
  }
  // The bag and near boot hide part of the far leg in the master. Continue
  // the fabric grain along each trouser seam, below the visible panels.
  function trousers(leg,side) {
    const far=side==='far';
    const edge=far?[406,599,538,595,553,658,531,717,490,792,439,845,366,853,330,815]:
      [420,612,468,570,561,602,606,708,548,756,468,738];
    panel(leg,edge,.25,4,(u,v)=>{
      const dx=u-(484+(v-640)*(far?-.435:.447));
      const x=Math.round((far?397:515)+Math.max(-41,Math.min(40,dx*.52)));
      const y=(far?802:665)+(v%23);
      const p=4*(x+width*y);
      return tint([data[p],data[p+1],data[p+2]],far ? .86 : .94);
    });
  }
  return {bone,panel,flex,trousers};
}

// The walk continues behind two foreground pillars. Hide the return
// journey there so the first and last frames share both pose and velocity.
export function messenger(scene) {
  const {bone,panel,flex,trousers}=tailor(scene);
  const root=scene.joint('messenger',undefined,[-41,-37,0]);
  root.dot([0,0,5.2],[0,-1,0],.0001,'161327');
  root.at=pivot;
  root.animate(1080,q=>{
    const t=q*18, elapsed=t<9?t:t-18;
    const visible=1-smooth((t-3.55)/.12)+smooth((t-14.78)/.12);
    const x=t<3.67 || t>14.78 ? elapsed : lerp(3.67,-3.22,(t-3.67)/11.11);
    return trs([speed*x,0,(visible-1)*15],Math.max(.001,visible));
  });
  const hips=bone('hips',root,pivot);
  hips.animate(1080,q=>trs([0,0,hip(q*18)]));

  const jacket=bone('shell',hips,pivot);
  jacket.animate(540,q=>{
    const t=tau*q*18;
    return trs([0,-.064*Math.sin(t),-.067*Math.sin(2*t-.72)],1,1.55*Math.cos(t-.25),axis);
  });
  const hood=bone('hood',jacket,[539,253,-.09]);
  hood.animate(540,q=>{
    const t=q*18;
    const look=beat(t,1.68,.4)+.72*beat(t,2.37,.32);
    return trs([.035*look,0,.069*Math.cos(tau*2*t)],1,
      -.9*Math.cos(tau*t-.69)-4.5*look+1.1*Math.sin(tau*2*t-.82),axis);
  });

  const hair=bone('hair',hood,[545,166,-.28]);
  panel(hair,[464,194,500,153,559,126,578,139,545,168,532,190,556,208,554,234,465,231],.12,2);
  flex(hair,[538,179,-.3],[487,229,-.28]);
  hair.animate(540,q=>trs(undefined,1,3.1*Math.sin(q*18*tau*2-.8)+1.8*Math.cos(q*18*tau*3),axis));

  const lid=bone('lid',hood,[612,162,-.09]);
  lid.animate(1080,q=>{
    const t=q*18,close=beat(t,2.21,.057)+beat(t,16.86,.058);
    return trs([0,.04*close,-.026*close],[1,1,1-.97*close]);
  });
  function eye(x,y,p,color,gap) {
    const dx=(x-612)/17, dy=(y-162-.23*(x-612))/10.8;
    if(dx*dx+dy*dy>1) return false;
    const [u,,v]=local([x,y,0],lid.at);
    lid.dot([u,p[1]-.027,v],[0,-1,0],gap*.96,color);
    hood.dot(p,[0,-1,0],gap*.96,Math.abs(dy-.19+dx*dx*.24)<.17?'3e151f':'f9a371');
    return true;
  }
  panel(hood,[301,302,280,130,405,10,619,11,706,90,703,184,651,207,637,244,558,240,491,226,
    459,225,463,241,501,265,528,289,491,281,420,296,377,307],.47,2,'101528',eye);

  const tie=bone('streamer',jacket,[394,309,.34]);
  const end=bone('ribbon',tie,[308,362,.39]);
  panel(end,[119,379,214,330,299,340,353,298,403,303,359,354,319,398,273,454,241,514,
    181,527,195,450,236,394,169,440,116,447],.075,3);
  flex(end,[308,362,.39],[162,425,.38]);
  tie.animate(540,q=>trs(undefined,1,5.5*Math.sin(18*tau*q*2)+4*Math.sin(18*tau*q),axis));
  end.animate(540,q=>trs(undefined,1,10*Math.sin(18*tau*q*2-1.2)-4.5*Math.sin(18*tau*q*3),axis));

  const arm=bone('sleeve',jacket,[470,328,-.32]);
  panel(arm,[295,496,332,392,399,354,448,289,481,279,514,303,538,392,518,428,
    567,403,577,357,609,342,634,341,652,389,637,410,596,444,522,489,487,535,
    415,579,385,575,301,542],.31,3);
  arm.animate(540,q=>trs([0,0,.031*Math.cos(tau*36*q-.78)],1,1.16*Math.sin(18*tau*q-.95),axis));

  const bag=bone('satchel',jacket,[449,602,-.49]);
  panel(bag,[227,682,245,576,322,564,441,594,471,633,446,737,422,762,300,759,242,735],.29,3);
  flex(bag,[449,602,-.49],[260,742,-.52]);
  bag.animate(540,q=>trs([0,-.05*Math.cos(tau*q*18),.065*Math.sin(tau*q*36-.67)],1,
    3.6*Math.sin(tau*q*18-.73)+1.8*Math.cos(tau*q*36-.73),axis));

  const hem=bone('hem',jacket,[644,487,-.11]);
  panel(hem,[631,455,650,452,691,550,691,633,657,635,636,610],.14,3);
  flex(hem,[644,476,-.11],[659,618,-.11]);
  hem.animate(540,q=>trs(undefined,1,-5*Math.sin(18*tau*q+.2),axis));
  panel(jacket,[315,210,531,209,581,240,665,256,689,613,610,630,606,606,530,613,456,624,
    408,623,305,574,307,460,325,408,366,370,384,332,392,306],.44,3,'874515');
  panel(hips,[351,595,409,553,561,556,606,602,606,665,590,710,550,738,483,751,392,725,370,703],.29,4,
    (u,v)=>u>599?'774042':u>589?'473342':v>700?'191928':u>520?'25253a':'1e202c');

  legs.forEach((leg,i)=>{
    const {side,knee,ankle,depth}=leg;
    const thigh=bone(side+'_thigh',hips,[484,640,depth]);
    const shin=bone(side+'_shin',thigh,[...knee,depth]);
    const boot=bone(side+'_boot',shin,[...ankle,depth]);
    [thigh,shin,boot].forEach((segment,index)=>{
      segment.animate(1080,q=>trs(undefined,1,angles(leg,frac(q*18+i*.5))[index],axis));
    });
    // The far toe is already folded in the contact drawing. Set the
    // forefoot level under load using the same hinge as the contact hull.
    if(i) {
      const sole=bone('forefoot',boot,[...toe,depth]);
      sole.animate(1,()=>trs(undefined,1,leg.tilt,axis));
      panel(sole,[211,1394,233,1350,275,1330,336,1362,340,1430,196,1430],.21,2);
      panel(boot,[203,1350,244,1326,273,1352,270,1376,232,1406,192,1385],.1,2,
        (u,v)=>u-v> -1088?'5d4b54':u-v> -1095?'242032':'181624');
    }
    panel(boot,i?[68,1374,125,1280,164,1260,173,1229,209,1220,258,1246,
      288,1331,332,1364,331,1430,201,1431]:
      [635,1243,738,1239,766,1291,857,1337,907,1352,923,1431,609,1431],.245,2);
    panel(shin,i?[184,1260,169,1184,210,1033,280,960,318,934,356,927,403,955,
      368,1100,219,1272]:
      [537,969,604,936,642,926,705,978,730,1250,713,1297,667,1299,581,1154],.256,2,'181829');
    panel(thigh,i?[283,943,339,757,427,592,535,593,548,702,473,815,398,993,302,1004]:
      [404,710,429,615,606,610,649,776,690,912,669,991,570,988,516,853],.34,3);
    trousers(thigh,side);
    panel(boot,i?[172,1256,192,1228,228,1231,239,1287,191,1298]:
      [665,1287,679,1254,717,1242,744,1309,708,1338,669,1321],.17,3,()=> '171724');
  });
  return scene.source;
}
