import { tau, tint, trs } from '../surface.mjs';

const pitch=.07, unit=100/941;
const stone='152744';
const scenePoint=(u,v,y)=>[(u-836)*unit,y,(50+(470.5-v)*unit-y*Math.sin(pitch))/Math.cos(pitch)];
const pigment=({width,height,data},x,y)=>{
  const i=(Math.max(0,Math.min(height-1,Math.round(y)))*width+Math.max(0,Math.min(width-1,Math.round(x))))*4;
  return [data[i],data[i+1],data[i+2]];
};
const seed=n=>{const s=Math.sin(n*873.141)*673.46;return s-Math.floor(s);};
const delta=(a,b)=>a.map((v,i)=>v-b[i]);

// Inner silhouettes of the two canal-side towers. The skyline continues
// behind them, so a change of viewing angle opens an actual street canyon.
const left=[[0,540],[124,540],[143,568],[163,568],[172,549],[245,551],[260,537],
  [350,539],[364,523],[472,524],[487,547],[502,547],[529,527],[543,552],[555,550],
  [576,526],[626,526],[645,569],[669,568],[675,553],[694,587],[718,579],[728,594],
  [751,590],[774,569],[871,572]];
const right=[[0,1218],[48,1216],[63,1190],[92,1188],[104,1180],[117,1150],[133,1153],
  [144,1161],[157,1155],[176,1152],[184,1142],[199,1142],[216,1104],[229,1100],
  [247,1107],[285,1108],[300,1090],[321,1097],[348,1101],[365,1108],[438,1106],
  [459,1112],[468,1089],[480,1084],[520,1105],[535,1084],[574,1080],[596,1104],
  [610,1066],[625,1066],[639,1035],[648,1040],[680,1033],[692,1027],[731,1037],
  [751,1034],[768,1046],[871,1044]];
function edge(lines,v) {
  const i=lines.findIndex(([y])=>y>v);
  if(i<1)return lines.at(-1)[1];
  const [a,x]=lines[i-1],[b,z]=lines[i];
  return x+(z-x)*(v-a)/(b-a);
}

// Values are measured façade depths. Small recesses under eaves, ducts
// and balconies are sampled on both risers instead of using flat cards.
function depth(x,v) {
  if(x<130)return v>579?-11:v>277?-6:-2;
  if(x<428) {
    if(v>677)return -7;
    if(x>287&&x<397&&v>=244&&v<=553)return -5.3;
    if(v<244)return v>174?-4.2:v>135?-2:-3.4;
    if(x>236)return v>513?-3.6:-2.8;
    return (Math.floor((v+19)/81)%2)*1.27-1.1;
  }
  if(x<570)return v<269?-3.4:v>635?-1.6:x<474?-4.3:-1;
  if(x<1200)return v>655?-1:v>560?1.7:v>455?3.1:v>209?1.3:4.5;
  if(x<1510) {
    if(v<235)return 2.4;
    if(v<541)return x>1350?-4:-1.31;
    return v>702?-8.4:v>587?-4:-2.4;
  }
  return (v>555?-11.7:x<1571?-2.1:-6.1);
}

export function towers(scene,art,hologram=scene) {
  const root=scene.joint('canal');
  const water=Array.from({length:9},(_,i)=>{
    const row=scene.joint('water_'+i,'canal');
    row.animate(100,q=>trs([.52*Math.sin(tau*7*q+i*1.84),0,.06*Math.sin(tau*11*q+i*3.1)]));
    return row;
  });
  const sign=scene.joint('neon','canal');
  const koi=hologram.joint('scales');
  koi.animate(108,q=>trs([.028*Math.sin(3*tau*q),-.06,.044*Math.sin(4*tau*q)]));
  const wheel=scene.joint('turbine','canal',scenePoint(1382,221,1.99));
  wheel.animate(181,t=>trs([0,0,0],1,-720*t,[0,1,0]));
  // Only the six exposed blades spin. The edge and the falling water are static.
  const upper=scene.joint('cascade','canal');
  upper.animate(144,t=>trs([.058*Math.sin(14*tau*t),0,.21*Math.sin(t*tau*12)]));
  const face=(x,v)=>x<836?x<edge(left,v):x>edge(right,v);
  const step=2;
  for(let v=0;v<870;v+=step) {
    const l=edge(left,v),r=edge(right,v);
    for(let x=0;x<1672;x+=step){
      if(x>l && x<r)continue;
      const color=pigment(art,x,v);
      const bright=color[1]/255;
      const turbine=((x-1382)/55)**2+((v-221)/53)**2<1 && (v<232||x<1355);
      const fish=x>1220&&x<1510&&v>260&&v<608&&color[1]>95&&color[2]>119&&color[1]>color[0]*1.95;
      const light=x>287&&x<397&&v>=244&&v<=553&&color[0]>161;
      const y=depth(x,v)-Math.round(bright*2)*.118;
      const p=scenePoint(x,v,y);
      if(turbine||light||fish)root.dot(p,[0,-1,0],.195,tint(color,.17));
      if(turbine){
        const local=delta(scenePoint(x,v,1.7),scenePoint(1382,221,1.99));
        wheel.dot(local,[0,-1,0],.205,color);
      } else if(fish||light){
        const hand=fish?upper:sign;
        const pen=fish&&x>1264? koi:hand;
        pen.dot(scenePoint(x,v,y-.305),[0,-1,0],.193,color);
      } else root.dot(p,[0,-1,0],.19,color);
      // Return walls and soffits recede in discrete masonry courses.
      for(const [du,dv] of [[2,0],[-2,0],[0,2],[0,-2]]){
        const n=x+du,m=v+dv;
        if(n<0||n>=1672||m<0||m>=870)continue;
        const limit=face(n,m)?depth(n,m):11.5;
        if(limit-y<.72)continue;
        for(let k=y+.23;k<=limit;k+=.43){
          const a=scenePoint(x+du*.4,v+dv*.4,y);
          const lit=Math.floor(k*2)%8===0 && Math.floor(v/14)%4===0;
          root.dot([a[0],k,a[2]],[du/2,0,-dv/2],.322,lit?'a87742':tint(color,.38+.21*seed(k)));
        }
      }
    }
  }
  for(let i=0;i<9;i++) for(let row=0;row<5;row++){
    const v=870+2*(i+row*9);
    for(let x=0;x<1672;x+=2){
      const p=scenePoint(x,v,-3);
      const color=pigment(art,x,v);
      water[i].dot(p,[0,-1,0],.213,tint(color,1-Math.max(0,v-911)*.015));
    }
  }
  // A few structural backs visible around the edges of the cut masonry.
  for(const side of [-1,1]){
    root.box([side*67,16,42],[45,7,83],stone,1.08);
  }
}

// Separate light passes use the same world projection. The distant skyline
// continues behind the stepped façades even when viewed from the side.
export function skyline(scene,art,sunset=false) {
  const sky=scene.joint('sky');
  sky.animate(72,q=>trs([.57*Math.sin(tau*q),0,0]));
  for(let v=-102;v<=942;v+=3)for(let x=120;x<1551;x+=3){
    const u=(x-836)/716;
    const i=sunset?(u*.47+.5)*art.width:836+u*290;
    const j=sunset?(v+46)*art.height/1019:v;
    const color=pigment(art,i,j);
    const pos=scenePoint(x,v,51-11*u*u);
    sky.dot(pos,[0,-1,0],.291,tint(color,sunset?.97:.89));
  }
  if(sunset)scene.source.params.day={kind:'scalar',min:0,max:1,default_value:0,allow_host:true};
}
