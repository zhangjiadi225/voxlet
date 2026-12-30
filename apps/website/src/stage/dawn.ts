import { canvas } from './parts';
import { clamp, ease, introMs, introFade, prologueMs, mix, screenPoint, type Frame, type Point } from '../story/shots';
import { random } from '../journey/random';
import { aperture, roomOrigin, roomScale } from './home';

// The inexpensive harbor preview must never expose the old figure in the art.
// Cut the same opening as the live set before taking either level of detail.
export function dawn(surface:HTMLCanvasElement){
  const c=surface.getContext('2d')!;
  const cols=186,rows=105;
  const mask=canvas(cols,rows,()=>{});
  const g=mask.getContext('2d')!;
  const cells=g.createImageData(cols,rows);
  const start=Float32Array.from({length:cols*rows},(_,i)=>{
    const u=i%cols/cols,v=Math.floor(i/cols)/rows;
    const window=ease(.62,.73,u)*ease(.22,.41,v)*(1-ease(.66,.83,v));
    const skyline=.025+.44*Math.hypot((u-.54)*1.35,v-.4);
    const street=.22+.59*Math.hypot(u-.14,v-.81);
    const room=.64+.46*Math.hypot(u-.875,(v-.426)*.68);
    return Math.min(.84,mix(mix(skyline,street,ease(.38,.68,v)),room,window)+random(i)*.075);
  });
  let small:HTMLCanvasElement|undefined;
  function city(img:HTMLImageElement,room?:HTMLCanvasElement){
    // A coarse colour field can be shown before the room or the rig can
    // be decoded. Only the live set ever supplies detailed window pixels.
    small=canvas(cols,rows,b=>{
      b.scale(cols/1672,rows/941);
      b.drawImage(img,0,0);
      b.clip(new Path2D(aperture));
      // At low bandwidth use the adjacent lit panes until the empty room
      // arrives. Never reveal the former, baked-in figure in harbor.webp.
      if(room)b.drawImage(room,...roomOrigin,room.width*roomScale,room.height*roomScale);
      else b.drawImage(img,1180,400,115,202,1170,320,440,310);
    });
  }
  function paint(f:Frame,ms:number,ready:boolean){
    const {width:w,height:h,view:{x,y,scale:s}}=f;
    const t=clamp((ms-prologueMs)/(introMs-prologueMs));
    surface.hidden=ready&&(t>=1||f.ms>=introFade);
    if(surface.hidden){
      if(surface.width>1)surface.width=surface.height=1;
      return;
    }
    surface.style.opacity=String(1-ease(0,introFade,f.ms));
    if(surface.width!==w||surface.height!==h){surface.width=w;surface.height=h}
    const bg=c.createLinearGradient(0,0,0,h);
    bg.addColorStop(0,'#020c22');bg.addColorStop(.76,'#061c42');bg.addColorStop(1,'#030f28');
    c.fillStyle=bg;c.fillRect(0,0,w,h);
    if(t>0&&small){
      c.imageSmoothingEnabled=false;
      c.globalAlpha=(ready?.38:.7)*ease(0,.48,t);
      c.drawImage(small,x,y,1672*s,941*s);
      c.imageSmoothingEnabled=true;
    }
    const stars=Math.round(46+Math.min(100,w*h/13500));
    for(let i=0;i<stars;i++){
      const u=random(i*3+71),v=random(i*3+78),weight=random(i*3+146);
      if(u<.44&&v>.12&&v<.62)continue;
      const r=weight>.94?2.5:1.35;
      c.fillStyle=i%6?'#cce9ff':'#fff4d1';
      c.globalAlpha=(1-ease(.1,.71,t))*(.24+.5*weight+.13*Math.cos(i*27+ms/365));
      c.fillRect(Math.round(u*w),Math.round(v*h),r,r);
    }
    c.globalAlpha=1;
    if(!ready||!t)return;
    for(let i=0;i<start.length;i++){
      cells.data[i*4+3]=255*ease(start[i],start[i]+.16,t);
    }
    g.putImageData(cells,0,0);
    c.globalCompositeOperation='destination-out';c.imageSmoothingEnabled=false;
    c.drawImage(mask,x,y,1672*s,941*s);
    c.globalCompositeOperation='source-over';
  }
  return {city,paint};
}

function curve(a:Point,b:Point,c:Point,d:Point,t:number):Point{
  const k=1-t;
  const at=(i:number)=>k*k*k*a[i]+3*k*k*t*b[i]+3*k*t*t*c[i]+t*t*t*d[i];
  return [at(0),at(1)];
}

// A fixed beat for the period, then a location on the harbor route.
// Evaluate both the mesh and its light from this point, including on replay.
export function launch(f:Frame,ms:number){
  const {cubeX,cubeY,cubeSize:d}=f;
  const t=clamp((ms-prologueMs)/(introMs-prologueMs-270));
  const dip=ease(460,610,ms)*(1-ease(610,720,ms));
  const jump=ease(610,prologueMs+60,ms);
  const lift=4*jump*(1-jump);
  const breath=Math.sin(Math.PI*clamp(ms/735));
  // Carry the last few frames of the arc over the cut. The trail starts
  // from the same point even when late assets arrive or the viewport changes.
  f.intro={age:ms,progress:t,start:[cubeX+2.45*d,cubeY+.95*d]};
  const [x,y]=firstLight(f,t);
  f.cubeX=mix(cubeX,x,jump);
  f.cubeY=mix(cubeY,y,jump)+d*(.18*dip-1.45*lift);
  f.cubeSize=d*(1-ease(0,introFade,f.ms))*(1+.095*breath+.11*lift)*(1-.52*ease(0,.26,t))*(1-ease(introMs-270,introMs,ms));
  f.yaw=.47+.36*ease(0,625,ms)+1.42*ease(580,1100,ms)+t*2.1;
}

export function firstLight(f:Frame,t:number):Point{
  const {width:w,height:h,view}=f;
  const start=f.intro!.start,end=screenPoint(view,[1463,401]);
  if(!t)return start;
  const train=screenPoint(view,[234,768]),bend=screenPoint(view,[641,663]);
  if(f.portrait||train[0]<0||train[1]>h-18){
    return curve(start,[start[0]+.22*w,h*.65],[end[0]-.52*w,end[1]+.2*h],end,ease(0,1,t));
  }
  // Match the incoming and outgoing tangents along the viaduct.
  const rail=screenPoint(view,[392,735]);
  const summit=screenPoint(view,[527,722]);
  if(t<.33)return curve(start,[start[0]+.04*w,start[1]+.46*h],
    [train[0]-(rail[0]-train[0])*1.1,train[1]-(rail[1]-train[1])*1.1],train,t/.33);
  if(t<.63)return curve(train,rail,summit,bend,(t-.33)/.30);
  const launch:Point=[bend[0]+(bend[0]-summit[0])*.37/.30,bend[1]+(bend[1]-summit[1])*.37/.30];
  return curve(bend,launch,[end[0]-.08*w,end[1]+.34*h],end,(t-.63)/.37);
}
