import { canvas, cut, local, origin, type Box, type Cast, type Pose } from './parts';
import { rail, sail, windowLamp } from './harbor';
import { portrait, greet } from './greeting';
import {anchor,poses,growth} from '../landscape/layout';
import { ease, mix, pushMs, pullback, greetingTime, sparkAt, crouch, turnAt, offerAt, hello, windowLight, type Frame, type Point } from '../story/shots';

export const harborSection = '港湾';
type Piece=[string,string,Box,string?,Point?];
// Back to front. Each traced object is removed from the preceding plates,
// including the old window. Moving the front wall cannot reveal the old girl.
const harbor:Piece[]=[
  ['dusk','暮色天空',[0,0,1672,941]],
  ['clouds','港湾云层',[0,0,1530,515],'M0 0 H418 L615 120 L703 106 L919 233 L1248 203 L1512 84 V363 L1090 414 L376 462 L0 378Z'],
  ['sail','天空中的红帆',[1048,80,48,74]],
  ['shore','远山和港口',[0,377,1153,409],'M0 377 L455 547 L646 477 L1115 553 L1128 779 H0Z'],
  ['terraces','港湾西街',[0,412,680,529],'M0 423 L69 422 L104 523 L360 530 L643 622 L680 941 H0Z'],
  ['lower_town','海边街区',[291,573,862,368],'M292 914 L586 771 L759 717 L817 661 L970 653 L997 573 L1121 577 V941 H292Z'],
  ['viaduct','跨海铁路',[0,601,705,340],'M0 825 L574 666 L585 629 L526 609 Q712 638 632 742 L625 815 L383 905 L324 878 L309 941 H0Z'],
  ['city_train','港湾列车',[207,698,226,99],'M210 783 L218 724 L417 702 L431 744 L272 787Z'],
  ['tower','外墙与屋顶',[995,52,677,889],'M1004 941 L1011 608 L1096 606 L1100 375 L1019 347 L1038 314 L1487 187 L1486 125 L1672 60 V941Z'],
  ['antenna','天线',[1160,83,196,170],'M1160 133 L1328 87 L1338 136 L1280 148 L1284 247 L1260 251 L1260 162 L1203 184 L1196 177 L1225 147 L1160 153Z'],
  ['eaves','金色遮雨檐',[1152,255,406,146],'M1153 363 L1200 329 L1553 258 L1503 315 L1496 344 L1158 397Z'],
  ['balcony','阳台栏杆',[1000,606,566,163]],
  ['roof','湿瓦',[1088,751,516,170],'M1089 862 L1322 750 L1601 776 V913Z'],
  ['bough','前景枝叶',[1248,612,424,329],'M1248 941 L1327 867 L1389 849 L1490 738 L1534 723 L1582 623 L1672 613 V941Z'],
];
const home:Piece[]=[
  ['house','窗边 · 墙体',[222,0,1448,941],'M226 3 L300 1 L330 548 L360 585 L312 941 H1670 V0 H226Z'],
  ['interior','木质内墙',[701,62,675,670],'M702 123 L1375 62 V730 H702Z'],
  ['bookcase','书柜',[1172,190,199,494],'M1195 206 L1370 191 V677 H1193Z'],
  ['books','书架与藏书',[891,151,278,148],'M896 153 L1158 217 L1164 297 L893 262Z'],
  ['light','吊灯',[1125,81,133,134],'M1180 90 H1199 L1202 103 L1248 135 L1246 202 Q1191 220 1128 200 L1128 141 L1175 104Z',[1187,92]],
  ['vine','室内垂藤',[709,123,230,309],'M711 173 L790 127 L929 159 L922 202 L869 230 L819 428 L771 354 L713 333Z',[794,152]],
  ['panes','左侧玻璃窗',[461,121,215,589],'M462 150 L669 125 V703 H462Z'],
  ['shutter','打开的窗扇',[1360,6,204,768],'M1366 89 L1540 7 L1559 15 L1559 766 L1363 728Z',[1370,407]],
  ['flowers','窗台红花',[251,470,397,349],'M261 646 L371 518 L463 473 L508 484 L524 544 L594 526 L637 622 L561 703 L533 809 H355Z',[451,795]],
  ['ledge','木窗台',[690,675,673,65]],
  ['rail','铁艺栏杆',[314,780,1356,161],'M315 793 L1670 823 V941 H315Z'],
  ['awning','窗檐',[357,0,1010,129],'M357 0 H1367 L1376 16 L364 128Z'],
];
function slice(cast:Cast,image:HTMLImageElement,list:Piece[],exclude?:string){
  const sheet=canvas(image.width,image.height,c=>c.drawImage(image,0,0));
  const ctx=sheet.getContext('2d')!;
  ctx.globalCompositeOperation='destination-out';
  if(exclude)ctx.fill(new Path2D(exclude));
  const pieces=list.slice().reverse().map(([id,title,box,path,pivot])=>{
    const [x,y,w,h]=box;
    const tile=cut(sheet,box,path);
    if(path){
      ctx.fill(new Path2D(path));
      if(id==='vine'||id==='light'){
        ctx.save();
        ctx.clip(new Path2D(path));
        ctx.globalCompositeOperation='source-over';
        ctx.drawImage(image,940,310,170,304,x,y,w,h);
        ctx.restore();
      }
    }
    else ctx.fillRect(x,y,w,h);
    return {id,title,tile,pivot:pivot&&[pivot[0]-x,pivot[1]-y] as Point};
  });
  for(const {id,title,tile,pivot} of pieces.reverse())cast.add(id,title,tile,pivot);
}

export const aperture='M1175 393 L1518 339 L1595 328 V617 H1175Z';
export function opening(cast:Cast,city:HTMLImageElement){
  cast.section=harborSection;
  cast.add('twilight','天光',canvas(1672,941,c=>{
    const grad=c.createLinearGradient(0,0,0,941);
    for(const [i,color] of ['#082147','#354d8e','#785a84','#203563','#071630'].entries())
      grad.addColorStop(i/4,color);
    c.fillStyle=grad;c.fillRect(0,0,1672,941);
  }));
  slice(cast,city,harbor,aperture);
}
export function roomAssets(cast:Cast,room:HTMLImageElement,actor:HTMLImageElement){
  cast.section='窗与房间';
  slice(cast,room,home);
  portrait(cast,actor);
}
export function returnWindow(cast:Cast){
  cast.section='山顶的窗';
  for(const [id,title] of home)cast.instance('return_'+id,id,'山顶 · '+title);
}
export function roomPreview(cast:Cast){
  return canvas(1670,941,c=>{
    for(const [id,,[x,y]] of home)c.drawImage(cast.sources.get(id)!.tiles[0],x,y);
  });
}

export const roomOrigin:Point=[1012,340];
export const roomScale=.38;
function place(base:Pose,[id,,[u,v],,pivot]:Piece,cast:Cast,angle=0,x=0,y=0){
  return cast.put(id,local(base,(pivot?.[0]??u)+x,(pivot?.[1]??v)+y,angle));
}
export function distantWindow(cast:Cast,f:Frame,progress:number){
  const shop=poses.get('shop')!;
  const visible=ease(.79,1,growth(shop,progress));
  if(!visible)return;
  const [x,y]=anchor('shop',windowLight);
  const size=.084*shop.scale*visible;
  const sill=local({...origin,...f.view},x,y,-5,size);
  let root=local(sill,-1062,-468);
  for(const [id,title,box,path,pivot] of home){
    const p=place(root,['return_'+id,title,box,path,pivot],cast);
    if(id==='house')root=local(p,-222,0);
  }
}

export function windowScene(cast:Cast,f:Frame){
  const {width:w,height:h,view}=f;
  const root={...origin,...view};
  const t=ease(0,pushMs,f.ms)*(1-pullback(f.ms));
  const clock=f.reduced?0:f.time;
  cast.put('twilight',local(root,0,0));
  let tower=root;
  for(const part of harbor){
    const id=part[0];
    const dx=id==='bough'&&!f.reduced?1.5*f.pointer[0]*(1-t):0;
    if(id==='sail')sail(cast,root,f,t);
    else if(id==='city_train')rail(cast,root,f);
    else if(id==='tower'){
      const p=place(root,part,cast);
      tower=local(p,-995,-52);
    }else place(['eaves','roof','balcony','antenna'].includes(id)?tower:root,part,cast,0,dx);
  }
  const house=local(tower,...roomOrigin,0,roomScale);
  let room=house;
  for(const part of home){
    const id=part[0];
    const angle=id==='light'?.5*Math.sin(clock/631):id==='vine'?.52*Math.sin(clock/820):0;
    if(id==='house')room=local(place(house,part,cast),-222,0);
    else{
      const actor=place(room,part,cast,angle);
      if(id==='light'&&!actor.hidden)f.lamp=windowLamp(actor);
    }
  }
  const {ms}=f;
  const sill=local(room,1062,703);
  f.sill=[sill.x,sill.y];
  if(ms>=turnAt)return;
  // Duck to collect the lamp. Change from the leaning portrait to the
  // side rig only when the actual window ledge hides her face and body.
  const coil=ease(hello+75,turnAt,ms);
  const duck=ease(crouch,turnAt+55,ms);
  const mark=local(room,1062-16*coil,703+460*duck,-4*coil,.555*(1-.07*coil));
  const {spark,glow}=greet(cast,mark,{
    ms:greetingTime(ms),time:f.time,pointer:f.reduced?[0,0]:f.pointer,
    reduced:f.reduced,holding:ms===hello,weight:f.drawing?.points.length,coil,
  });
  f.star=[spark.x,spark.y];
  f.light=glow;
  if(ms>hello){
    const close=ease(hello+70,turnAt-125,ms);
    f.star=[mix(spark.x,sill.x-4*sill.scale,close),
      mix(spark.y,sill.y,close)-Math.sin(Math.PI*close)*sill.scale*34];
    f.light*=1-ease(turnAt-205,turnAt-40,ms);
  }else if(f.lamp&&ms>offerAt-100&&ms<hello){
    // The same pixel that lit the hanging lamp is lent to the visitor.
    const t=ease(offerAt-100,sparkAt,ms);
    f.gift=true;
    f.cubeX=mix(f.lamp[0],spark.x,t)-w*.058*Math.sin(t*Math.PI);
    f.cubeY=mix(f.lamp[1],spark.y,t)-h*.041*Math.sin(t*Math.PI);
    f.cubeSize=Math.min(w,h)*.043*ease(0,.24,t)*(1-ease(sparkAt-100,hello,ms));
    f.yaw=.8+t*2.4;
  }
}
