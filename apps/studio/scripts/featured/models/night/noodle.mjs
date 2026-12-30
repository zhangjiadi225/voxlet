
import { plate } from '../../images.mjs';
import { tau, tint, trs } from '../surface.mjs';

// The original street elevation is 1672 × 941. Positive depth comes out
// towards the viewer. Store the illuminated finish on the actual joinery.
const width=1672, sill=746;
const unit=52/width;
const xOf=u=>-67+u*unit;
const sat=t=>Math.min(1,Math.max(0,t));
const mix=(a,b,t)=>a+(b-a)*t;
const zOf=(v,d)=>1.5+(sill-v)*.028+(d-29.6)*.157*sat((sill-v)/140);
const point=(u,v,d)=>[xOf(u),-d,zOf(v,d)];
const front=[0,-1,0];
const yAxis=[0,1,0];
const seed=n=>{ const a=Math.sin(86.491*n+11.14)*8736.122; return a-Math.floor(a); };
const wash=(a,b,t)=>a.map((c,i)=>Math.round(mix(c,b[i],sat(t))));

function drawing({width:w,height:h,data}) {
  return (u,v)=>{
    const i=4*(Math.round(sat(u/1671)*(w-1))+w*Math.round(sat(v/940)*(h-1)));
    return [data[i],data[i+1],data[i+2]];
  };
}

// A measured section of the lane. Successive layers replace the visible
// face, retaining jambs, reveals and overhanging lips at every depth change.
function blockout(scene) {
  const depth=new Float32Array(width*sill).fill(26);
  const active=new Uint8Array(depth.length);
  const pieces=[null,{detached:true}];
  function moving(id,u,v,d,pose) {
    const origin=point(u,v,d);
    const node=scene.joint('noodle_'+id,'noodle',origin);
    node.animate(216,q=>pose(tau*q));
    return pieces.push({node,origin})-1;
  }
  function shape(loop,d,id=1) {
    const xs=loop.filter((_,i)=>i%2===0), ys=loop.filter((_,i)=>i%2===1);
    for(let v=Math.min(...ys);v<Math.max(...ys);v++){
      const hit=[];
      for(let i=0,j=xs.length-1; i<xs.length; j=i++) {
        if((ys[i]>v)!==(ys[j]>v))hit.push(Math.ceil(xs[i]+(v-ys[i])*(xs[j]-xs[i])/(ys[j]-ys[i])));
      }
      hit.sort((a,b)=>a-b);
      for(let i=0;i<hit.length;i+=2){
        for(let u=hit[i];u<hit[i+1];u++){
          const k=v*width+u;
          depth[k]=typeof d==='number'?d:d(u,v);
          active[k]=id;
        }
      }
    }
  }
  function panel(l,t,r,b,d) {
    for(let v=t;v<b;v++){
      if(typeof d==='number')depth.fill(d,v*width+l,v*width+r);
      else for(let u=l;u<r;u++)depth[v*width+u]=d(u,v);
    }
  }
  function tube(x,y,r,h,d) {
    panel(x-r,y,x+r,y+h,u=>d+r*unit*Math.sqrt(1-((u-x)/r)**2));
  }
  function trim(l,t,r,b,d,n=6) {
    panel(l,t,r,t+n,d); panel(l,b-n,r,b,d);
    panel(l,t,l+n,b,d); panel(r-n,t,r,b,d);
  }
  // Alley between two blocks, the recessed apartments and their sills.
  panel(63,0,190,sill,20.23);
  panel(0,0,67,sill,27.8);
  panel(0,361,46,sill,29.1);
  panel(0,234,67,328,29.65);
  panel(31,229,57,335,29.98);
  panel(26,325,43,707,30.15);
  panel(185,0,258,163,27.2);
  panel(164,51,266,129,28.56);
  trim(164,51,266,129,28.82);
  panel(167,425,201,746,30.27);
  for(const [l,r] of [[309,423],[442,691],[769,958],[1132,1182],[1283,1498],[1499,1609]]){
    panel(l,0,r,116,24.78);
    for(let u=l;u<r;u+=47)panel(u,0,u+6,113,26.4);
    panel(l,58,r,68,26.37);panel(l,92,r,113,26.46);
  }
  for(const [l,r,t] of [[440,693,66],[1288,1495,32],[1499,1607,35]]){
    for(let u=l;u<r;u+=32)panel(u,t,u+4,100,27.33);
    panel(l,t,r,t+6,27.43);panel(l,92,r,113,27.68);
  }
  panel(959,0,1041,46,27.46);
  panel(1016,69,1198,159,29.56);
  trim(1024,66,1198,162,29.82);
  panel(1514,108,1604,178,28.76);
  panel(1205,0,1264,407,26.54);
  for(let v=7;v<408;v+=38)panel(1206,v,1263,v+5,28.43);
  panel(1204,0,1214,422,28.48);panel(1257,0,1266,419,28.48);

  // Eaves, the encaustic sign and the pitched oxidised copper awning.
  panel(229,166,1207,sill,26.6);
  panel(238,116,1199,186,(u,v)=>26.96+2.97*sat((v-118)/59)+.12*Math.cos(u*tau/43));
  panel(1024,117,1197,161,29.57);
  panel(242,177,1198,185,30.05);
  for(const x of [244,294,407,1038,1138,1197])panel(x,188,x+15,330,27.17);
  panel(418,183,1047,309,28.87);
  trim(417,182,1048,308,29.15,9);
  trim(431,193,1034,296,29.04,4);
  panel(353,305,1121,366,(u,v)=>27.74+2.98*sat((v-305)/48)+.071*Math.cos(u*tau/92));
  panel(353,352,1121,366,30.85);
  for(let u=364;u<1119;u+=49)panel(u,366,u+35,376,30.41);

  // Pots and crockery sit in front of a tiled kitchen recess. A shallow
  // central row of shelves continues under the counter on the left.
  panel(331,373,1128,603,24.03);
  panel(361,438,659,468,25.86);
  panel(401,385,607,454,26.2);
  panel(671,466,697,585,26.38);
  for(const [l,r,t,b] of [[703,817,470,581],[962,1129,454,594]]){
    panel(l,t,r,b,25.41);
    for(let v=t+19;v<b;v+=28)panel(l,v,r,v+9,26);
    trim(l,t,r,b,26.36);
  }
  panel(337,598,1129,745,28.2);
  for(let u=666;u<1127;u+=19)panel(u,619,u+4,733,28.34);
  for(const [l,r,t,b] of [[349,503,610,736],[510,653,610,736]]){
    panel(l,t,r,b,27.44);trim(l,t,r,b,28.56);
    panel(l,656,r,666,28.51);
  }
  panel(356,617,492,655,28.17);
  panel(359,680,475,729,28.11);
  panel(516,675,615,725,28.43);
  panel(337,592,1128,612,29.64);
  panel(338,595,1124,601,29.78);
  panel(337,727,1127,744,28.8);
  for(const [x,y,r] of [[358,554,17],[396,540,19],[444,566,27],[495,551,26]])tube(x,y,r,596-y,28.41);
  for(const u of [668,717,744,766,901,933,1044,1080])panel(u,570,u+26,594,29.36);
  panel(200,182,274,686,27.67);
  panel(193,427,252,479,28.28);
  panel(284,492,327,744,28.84);
  panel(285,626,322,678,29.43);
  panel(1129,314,1198,744,27.49);
  panel(1147,477,1176,744,28.3);
  for(const [x,r,t] of [[229,36,643],[1226,28,683],[1171,15,701]])tube(x,t,r,746-t,29.47);
  panel(185,577,270,643,29.48);
  panel(1187,490,1254,685,29.54);
  panel(1150,597,1187,707,30.04);

  // Recessed shutters, a pay phone and the chilled vending machine.
  panel(1268,194,1399,280,28.9);
  panel(1399,210,1439,265,28.24);
  panel(1424,272,1607,391,27.72);
  panel(1455,282,1587,386,28.84);
  panel(1411,391,1606,734,(u,v)=>26.3+.073*Math.cos(v*tau/12));
  panel(1257,422,1436,736,29.96);
  trim(1260,423,1438,736,30.15,11);
  panel(1277,441,1394,600,29.48);
  for(let v=482;v<605;v+=43)panel(1279,v,1396,v+7,30.21);
  panel(1286,675,1384,711,29.27);
  panel(1401,494,1431,585,30.19);
  panel(1487,597,1534,744,28.63);
  panel(1463,502,1546,619,29.81);
  trim(1463,502,1546,619,30.14);
  tube(1482,519,9,88,30.23);
  tube(1634,0,26,sill,29.57);
  panel(1585,379,1672,454,30.63);
  for(const v of [19,108,205,450,717])panel(1605,v,1662,v+10,30.56);

  const depthUnder=depth.slice();
  // Four enameled stools. Two customers are separate from the counter so
  // the edge can pass behind their elbows and their feet reach the rail.
  for(const x of [736,858,996,1097]){
    tube(x,670,6,70,31.42);
    panel(x-34,659,x+34,678,(u,v)=>31.77+.36*Math.cos((u-x)/23)-.016*(v-658));
    panel(x-25,737,x+25,745,31.87);
    for(let v=659;v<745;v++) {
      const w=v<678?34:v<737?6:25;
      active.fill(1,v*width+x-w,v*width+x+w);
    }
  }
  shape([800,659,879,660,877,723,866,741,822,741,812,693],31.28);
  shape([960,658,1031,661,1023,740,971,740],31.14);
  shape([819,544,820,523,830,511,857,510,870,525,870,543,886,552,913,596,899,610,
    895,631,904,659,864,657,825,660,799,654,812,612,790,604,786,590,803,554],
    (u,v)=>31.21+.81*Math.cos((u-845)/42)+.23*Math.sin((v-551)/48));
  shape([966,551,960,532,972,520,991,513,1008,530,1011,551,1033,569,1047,598,1037,617,1034,662,
    990,657,951,661,963,617,948,617,952,573],(u,v)=>31.05+.89*Math.cos((u-999)/32)+.17*Math.sin(v/21));

  // A scoop of noodles lifts and settles into the basket. Follow the
  // painted cuff and chopstick line; the steaming stockpot stays planted.
  shape([527,519,556,504,577,507,590,497,581,480,589,465,613,459,631,469,635,485,652,510,
    649,517,660,558,641,592,561,592,563,572,576,548,553,542],
    (u,v)=>27.83+.39*Math.cos((u-607)/39)+.16*Math.sin(v/14));
  shape([570,555,642,548,645,584,601,588,562,578,536,571,536,560,560,562],28.95);
  const ladle=moving('ladle',543,519,28.36,
    a=>trs([0,0,.07*Math.sin(4*a)],1,6.7*Math.sin(4*a-.5)+2.4*Math.sin(8*a-.85),yAxis));
  shape([520,474,526,474,525,481,539,486,528,488,537,498,545,507,533,530,518,518,507,493,
    504,490,501,549,485,549,484,483,495,482],28.42,ladle);
  // The diagonally stepped edge of each indigo noren swings on a rail.
  for(const [l,r,b] of [[350,451,457],[594,681,465],[686,810,467],[815,871,467],
    [874,921,467],[925,1024,455],[1031,1119,454]]){
    const cloth=moving('cloth_'+l,l,371,30.31,a=>trs([0,0,0],1,
      5.1*Math.sin(a*5-l*.011)+2.1*Math.sin(a*8-l*.015),[1,0,0]));
    shape([l,371,r,371,r,b-2,l,b],(u,v)=>30.26+.09*Math.cos(u*.25)+.16*sat((v-375)/88),cloth);
  }
  for(const x of [308,1164]){
    const phi=x*.002;
    const swing=moving('lamp_'+x,x,253,30.29,a=>trs([0,.071*Math.sin(4*a-phi),0],1,
      2.96*Math.sin(4*a+phi)+1.08*Math.sin(9*a-phi),yAxis));
    for(let v=253;v<489;v++){
      const w=v<266?3:v<279?26:v<392?55.8*Math.sqrt(Math.max(.25,1-((v-335)/67)**2)):
        v<409?25:v<430?7:11;
      for(let u=Math.ceil(x-w);u<=x+w;u++){
        const k=v*width+u;
        active[k]=swing;
        depth[k]=30.29+w*.03*Math.sqrt(Math.max(0,1-((u-x)/w)**2));
      }
    }
  }
  for(const [x,y,r,d] of [[202,89,29,28.67],[1074,112,31,29.72],[1156,111,30,29.72]]){
    const fan=moving('fan_'+x,x,y,d,a=>trs(undefined,1,180*a/Math.PI*(2*(x%4)+12),yAxis));
    for(let v=y-r;v<=y+r;v++)for(let u=x-r;u<=x+r;u++){
      if((u-x)**2+(v-y)**2>r*r)continue;
      active[v*width+u]=fan;
      depth[v*width+u]=d;
    }
  }
  return {depth,active,pieces,depthUnder};
}

export function noodleHouse(scene) {
  const ink=drawing(plate('noodle'));
  const base=scene.joint('noodle');
  const plan=blockout(scene);
  facade(base,ink,plan);
  returns(base,ink,plan.depth);
  cables(base);
  street(base,ink);
  ripples(scene,ink);
}

// Continue the tiles or the counter across the hidden back of a figure.
// They are visible when the camera eases away from the straight-on view.
function lining(ink,u,v) {
  if(u<343 || u>1118)return tint(ink(u<343?277:1133,504),.62);
  if(v<469)return tint(ink(u,480),.58);
  if(u<662)return tint(ink(451+u%21,v),.55);
  if(v<566)return ink(911+u%26,v);
  if(v<613)return ink(1049+u%27,v);
  return ink(672+u%21,v);
}

function facade(base,ink,{depth,active,pieces,depthUnder}) {
  const nx=558, nz=249, du=width/nx, dv=sill/nz;
  for(let j=0;j<nz;j++){
    const v=Math.floor((j+.5)*dv);
    for(let i=0;i<nx;i++){
      const u=Math.floor((i+.5)*du), k=u+width*v, d=depth[k];
      const color=ink(u,v), piece=pieces[active[k]];
      if(piece){
        const under=piece.detached?depthUnder[k]:v<172?d-.49:26.7;
        base.dot(point(u,v,under),front,.091,lining(ink,u,v));
      }
      const fine=v>450&&v<610&&u>462&&u<1124 || u>504&&u<621&&v>673&&v<725 ||
        v>195&&v<291&&u>497&&u<980 || u>1458&&u<1587&&v>286&&v<386;
      function face(x,y,r){
        const pos=point(x,y,d);
        const pigment=fine?ink(x,y):color;
        if(piece?.node)piece.node.dot(pos.map((p,a)=>p-piece.origin[a]),front,r,pigment);
        else base.dot(pos,front,r,pigment);
      }
      if(fine){
        for(const dx of [-.75,.75])for(const dy of [-.75,.75])face(u+dx,v+dy,.045);
      }else face(u,v,.083);
      function edge(neighbour,across) {
        const other=depth[neighbour], gap=d-other;
        if((across ? j : i)%2 || Math.abs(gap)<.22)return;
        if(active[k] || active[neighbour])return;
        const b=across?u-du*.5:u,t=across?v:v-dv*.5;
        const normal=across?[-Math.sign(gap),0,0]:[0,0,Math.sign(gap)];
        const pigment=gap>0?color:ink(neighbour%width,Math.floor(neighbour/width));
        const n=Math.ceil(Math.abs(gap)/.31);
        for(let l=0;l<n;l++){
          const a=(l+.5)/n;
          const s=gap>0?a:1-a;
          const tone=across?.75-.29*s:gap>0?.87-.18*s:.53;
          const fill=across?[35,29,49]:gap>0?[53,45,69]:[24,19,32];
          const alley=across&&b>55&&b<201;
          const finish=alley?tint(ink(45+Math.floor(s*12),v),.67):wash(pigment,fill,.39+.42*s);
          base.dot(point(b,t,d-a*gap),normal,.184,tint(finish,tone));
        }
      }
      if(i>0)edge(Math.floor((i-.5)*du)+width*v,true);
      if(j>0)edge(u+width*Math.floor((j-.5)*dv),false);
    }
  }
}

function street(base,ink) {
  // Store pavement, curb and reflected neon on three physical surfaces.
  for(let i=0;i<468;i++){
    const u=(i+.5)*width/468,x=xOf(u);
    for(let j=0;j<30;j++){
      const f=(j+.5)/30;
      const p=[x,-26.5-7.5*f,1.5];
      const joint=(i+23*Math.floor(j/10))%43===0 || j%10===0;
      const block=seed(Math.floor((i+23*Math.floor(j/10))/43)+43.7*Math.floor(j/10));
      const stone=wash([44,37,50],ink(u,750+seed(i+j*52)*2),.4);
      const sheen=joint?.45:.71+.29*block+.13*seed(i*37+j);
      base.dot(p,[0,0,1],.15,tint(stone,sheen));
    }
    if(u>61&&u<201){
      for(let j=0;j<25;j++)base.dot([x,-20.34-.25*j,1.5],[0,0,1],.16,ink(u,651+j*3.2));
    }
    for(let j=0;j<10;j++){
      const f=(j+.5)/10;
      base.dot([x,-34-.34*f,1.5*(1-f)],front,.11,ink(u,756+19*f));
    }
    for(let j=0;j<83;j++){
      const f=(j+.5)/83;
      base.dot([x,-34.35-13.65*f,.024],[0,0,1],.118,ink(u,775+165*f));
    }
  }
}

// Recessed masonry continues behind moving silhouettes. The side walls and
// stepped coping close the roofline from the train's elevated approach.
function returns(base,ink,depth) {
  for(let i=0;i<158;i++){
    const u=width*(i+.5)/158;
    for(let j=0;j<65;j++){
      const v=sill*(j+.5)/65;
      const color=wash(ink(u,v),[29,23,41],.68);
      base.dot(point(u,v,20),front,.316,tint(color,.56));
    }
    for(let d=20.16;d<26.61;d+=.31){
      if(u>62&&u<195)continue;
      base.dot([xOf(u),-d,1.5],[0,0,1],.283,tint(ink(u,741),.47));
    }
    const top=depth[Math.floor(u)];
    for(let d=20.14;d<top;d+=.31){
      const rim=d>top-.32;
      const color=rim?'565163':Math.floor(d*2)%6===1?'292636':'18192b';
      base.dot(point(u,0,d),[0,0,1],.289,color);
    }
  }
  for(const u of [0,width-1]){
    const normal=[u===0?-1:1,0,0];
    for(let j=0;j<83;j++){
      const v=Math.floor((j+.5)*sill/83);
      const outer=depth[v*width+u];
      for(let d=20.11;d<outer;d+=.255){
        const rim=Math.min(1,(outer-d)*.49);
        const color=wash(ink(u,v),j%9===0?[34,29,42]:[16,20,32],.69+.31*rim);
        base.dot(point(u,v,d),normal,.212,color);
      }
    }
  }
}

// Two utility looms span the alley and the service ladder. Highlights run
// along just the upper rim of the cable, picking up the nearest sign.
function cables(base) {
  const line=(a,b,sag,radius,light)=>{
    const n=Math.ceil(Math.hypot(...b.map((v,i)=>v-a[i]))/(radius*.81));
    for(let k=0;k<=n;k++){
      const f=k/n;
      const [x,y,z]=a.map((v,i)=>mix(v,b[i],f));
      const h=z-4*f*(1-f)*sag;
      base.dot([x,y,h],front,radius,'110f1d');
      if(light && k%2===0)base.dot([x,y-.027,h+radius*.63],front,radius*.46,light);
    }
  };
  const wire=(x,y,X,Y,d,sag,r,light)=>line(point(x,y,d),point(X,Y,d+.11),sag,r,light);
  wire(17,105,248,94,29.11,1.93,.083,'675565');
  wire(18,116,250,108,29.17,2.09,.056);
  wire(20,155,215,154,29.35,1.22,.041);
  wire(1281,129,1518,112,29.46,1.73,.081,'5e4b58');
  wire(1273,125,1513,126,29.41,2.06,.059);
  wire(1437,203,1626,181,30.12,.99,.072,'715466');
  wire(1440,213,1626,184,30.05,1.11,.051);
  for(const x of [308,1164]){
    line(point(x,229,27.5),point(x,254,30.3),.13,.054,'f3a042');
    line(point(x,254,30.32),point(x,268,30.32),0,.047);
  }
}

// Short broken specular traces drift across the illuminated strips in the
// pavement. Only the bright pixels move, leaving the paving joints fixed.
function ripples(scene,ink) {
  for(let k=0;k<5;k++){
    const wave=scene.joint('noodle_glint_'+k,'noodle');
    wave.animate(216,q=>trs([.117*Math.sin(q*tau*7+2.03*k),.092*Math.sin(q*tau*11+k),0]));
    for(let j=k;j<91;j+=5){
      const t=(j+.5)/91;
      for(let u=13;u<1665;u+=4){
        const c=ink(u,775+165*t);
        if(Math.max(...c)<182||seed(Math.floor(u/14)+j*17)<.44)continue;
        wave.dot([xOf(u),-34.35-13.65*t,.062],[0,0,1],.086,tint(c,1.23));
      }
    }
  }
}
