import type { VoxletCamera } from '@voxlet/web';
import { framing } from '../../../playback/framing';
import { beacons, footfall, overview, portScale, rail, scaleShot, soup, trafficAt, trainAt } from '../../../registries/featured/nightport';
import { viewBetween } from '../stage';
import { clamp, ease, flare, glow, gold, ice, pulse, ramp, seed, stroke, turn, type Pen } from './light';
import { cityView as shot, railCue } from './world';

const noodle=shot(-41,-28,9.65,31.4,.028,.266);
const kitchen=shot(-44.9,-29.6,8.1,18.35,-.055,.196);
const sign=shot(58,-3,57,44,-.17,.072);
const street=shot(0,-16,40,55,.067,.087);

export function portAt(camera:VoxletCamera,x:number,y:number,seconds:number) {
  const {project}=framing(camera);
  const hits:Array<{view:VoxletCamera; distance:number; lane?:number}>=[];
  const add=(shot:VoxletCamera,radius:number,lane?:number)=>{
    const view=scaleShot(shot);
    const [u,v]=project(view.target);
    const distance=Math.hypot(x-u,y-v)*camera.ortho_height_voxels/portScale;
    if(distance<radius)hits.push({view,distance,lane});
  };
  for(let i=0;i<3;i++){
    const car=trafficAt(seconds*1000/rail.duration,i);
    if(car.scale>.42)add(shot(car.x,car.y,car.z+1,24,-.068,.116),5.2,i);
  }
  add(noodle,24);
  add(kitchen,5.5);
  add(sign,24);
  add(shot(-53,-5,65,43,.15,.098),23);
  add(shot(47,-8,18,31,-.128,.086),14);
  add(street,23);
  return hits.sort((a,b)=>a.distance-b.distance)[0];
}

// Three inserts (boots, kitchen, signal) lead into one full hoist. Stay on
// the advancing side of the train until the final pullback to the harbour.
export function nightTrain(t:number) {
  const move=(a:number,b:number,from:VoxletCamera,to:VoxletCamera)=>viewBetween(from,to,ease(t,a,b));
  const crowd=shot(-40,-26,14,38,.027,.147);
  const relay=shot(-39.7,-12,77,32,.115,.073);
  const span=shot(0,-13,49,75,.05,.107);
  const nose=trainAt(railCue(t).train).x+9.6;
  if(t<1.86) {
    const q=ease(t,.21,1.75);
    return shot(-39.32+8.82*t-4.73*q,-37,2.36+3.4*q,5.2+7.1*q,-.032,.282-q*.151);
  }
  if(t<2.33)return move(1.86,2.33,shot(-27.64,-37,5.76,12.3,-.032,.131),noodle);
  if(t<3.08)return move(2.33,3.08,noodle,kitchen);
  if(t<3.99)return move(3.08,4.26,kitchen,crowd);
  if(t<5.38)return move(3.97,5.52,sign,shot(39,-11,49,62,-.052,.068));
  if(t<6.56)return move(5.27,6.7,relay,shot(-38,-12,63,50,.075,.084));
  if(t<9.42)return move(6.18,9.53,shot(-9,-16,38,59,-.136,.074),span);
  if(t<10.17)return move(9.42,10.17,span,shot(-9,-12,33.65,13.4,.165,.069));
  if(t<11.62){
    const follow=ease(t,10.17,11.62);
    const x=44-8*Math.log1p(Math.exp((49-nose)/8));
    return shot(x,-13,33.65+9.71*follow,13.4+39*follow*follow,.165-.338*follow,.069+.062*follow);
  }
  if(t<13.89)return move(11.62,13.89,shot(44,-13,43.36,52.4,-.173,.131),shot(0,0,50,95,-.105,.157));
  return move(13.89,17.85,shot(0,0,50,95,-.105,.157),overview);
}

function rain(c: Pen,t: number,h: number,night: number,wind: number) {
  const near=1-ease(h,13,88);
  const span=c.canvas.width/c.canvas.height;
  c.beginPath();
  for(let i=0;i<447;i++){
    const speed=1.017+seed(i+811)*1.918;
    const x=(seed(i)*span-t*.127*speed%span+span)%span-span*.5;
    const y=((seed(i+55)+t*speed)%1.14)-.62;
    const len=(.0047+near*.008)*speed;
    c.moveTo(x,y); c.lineTo(x+len*(wind*2.387-.121),y+len);
  }
  stroke(c,'#a5d3f8',.00094,.014+night*(.107+near*.04));
}

// Steam, splashes and rail sparks are projected at their world positions.
// The engine retains ownership of all opaque surfaces and moving mechanisms.
export function neon(c: Pen,camera: VoxletCamera,t: number,sequence: number,night: number) {
  const view=scaleShot(camera,1/portScale);
  const {project}=framing(view);
  const h=view.ortho_height_voxels;
  const {lift,train,unlock}=railCue(sequence);
  const front=ease(Math.cos(view.yaw_rad),-.1,.49);
  const point=(x: number,y: number,z: number) => {
    const [u,v]=project([x,y,z]);
    return [u,-v];
  };
  const light=(x: number,y: number,z: number,size: number,color: string,brightness: number) => {
    const [u,v]=point(x,y,z);
    if(Math.abs(u)>1.18||Math.abs(v)>.64) return;
    glow(c,u,v,Math.min(.24,size/h),color,brightness);
  };
  const dusk=front*(.23+.77*night);
  const flicker=1-pulse(t%4.12,.45,.043)*.34-pulse(t%4.12,.61,.06)*.47;
  for(const z of [47.9,54.8,61.1,68.6])light(-53,-5,z,13,'#ff321b',.38*dusk*flicker);
  for(const s of [-1,1]) {
    for(let i=1;i<=4;i++)light(s*(i*8.2),-17,35.8+27*lift,6.7,i===4?ice:gold,.275*dusk*(1-.49*unlock));
    light(s*40.8,-10,79.5,9.3,s===1?ice:gold,.276*dusk);
  }
  light(.3,-17,42.45+lift*27,14,'#ff3e1c',.44*dusk);
  light(35.85,-17,41.8+lift*27,9.5,ice,.56*dusk);
  light(-37.4,-17,42.1+lift*27,6.8,'#ff3314',.44*dusk);
  for(const [x,z] of [[52,44],[57,54],[64,64],[56,76]])light(x,-4,z,15,ice,dusk*.29);
  light(-57.42,-31,13.4,6.6,'#ff4221',dusk*.47);
  light(-30.86,-31,13.4,6.6,'#ff4221',dusk*.47);
  light(-44.14,-29,15.5,9,'#ff5b28',dusk*.28);
  light(-25.2,-30,6.4,5.9,ice,.39*flicker);
  light(-20.04,-28,12.63,5.2,'#ff4588',dusk*.52);
  for(let i=0;i<3;i++){
    const car=trafficAt(t/18%1,i);
    light(car.x+2.7*car.direction,car.y,car.z+.75,2.87,ice,car.scale*dusk*.86);
    light(car.x-2.7*car.direction,car.y,car.z+.75,2.21,'#ff2646',car.scale*dusk*.83);
  }
  const [sx,sy,sz]=soup;
  for(let i=0;i<27;i++) {
    const f=(seed(i+23)+t*.311)%1;
    const drift=Math.sin(i*1.079+f*8)*(.28+f*1.37);
    light(sx+drift+seed(i)*2-1,sy,sz+f*4.76,.31+f*1.02,'#ffeacf',front*.154*(1-f));
  }
  for(const [x,y,z,color] of beacons) {
    const low=z<60;
    const peak=pulse(((t*(low?1.81:.77)+x*.001)+1)%1,.54,.192);
    light(x,y,z,low?11:8,color,(low?unlock*front:.48)*(.229+.65*peak));
    if(low&&unlock>.1) {
      const [u,v]=point(x,y,z);
      flare(c,u,v,Math.min(.317,15/h),color,front*unlock*peak*.57);
    }
  }
  // The wet roadside catches the light as small, vertically broken strips.
  c.beginPath();
  for(let i=0;i<32;i++) {
    const dir=i%2===0;
    const f=(t*.65+seed(i))%1;
    const [u,v]=point((dir?-48:-29)+12*(seed(i+145)-.5),-35-seed(i+564)*11,.072);
    const radius=(.05+f*.68)/h;
    c.moveTo(u+radius,v); c.ellipse(u,v,radius,.227*radius,0,0,turn);
  }
  stroke(c,'#ff9959',Math.min(.002,.057/h),.24*dusk*(1-ease(h,65,175)));
  if (train>0&&train<1){
    const nose=trainAt(train);
    for(const s of [-1,1]){
      const [u,v]=point(nose.x+9.55,rail.y+s*2.12,rail.z+2.82);
      flare(c,u,v,Math.min(.395,17/h),ice,dusk*nose.scale*(.93+.16*s));
    }
    for(let i=0;i<rail.cars;i++){
      const car=trainAt(train,i);
      if (car.scale<.72) continue;
      light(car.x,-17,rail.z+4,9,gold,.19*dusk);
      c.beginPath();
      for(let n=0;n<29;n++){
        const f=(t*4.1+seed(43*i+n))%1;
        const d=seed(n+604);
        const [u,v]=point(car.x+(n%2?8:-8)-d*11*f,-16-f*3,rail.z+.15+2*f*(1-f)*6*d);
        c.moveTo(u,v);c.lineTo(u-(.33+d*1.824)/h,v+(f-.36)/h);
      }
      stroke(c,i%2?gold:ice,Math.min(.002,.101/h),.73*front);
    }
  }
  const transit = pulse(sequence,10.67,.89);
  if(transit>.02) {
    for (let i=0;i<8;i++) {
      const x=trainAt(train).x-i*14;
      light(x,-25,rail.z+2,23,i%2?ice:'#fff8b8',dusk*.169*transit);
      if(Math.abs(x)<141)light(x,-31,20,25,ice,dusk*.149*transit);
    }
  }
  if(h<70 && front>.08) {
    for(let k=0;k<8;k++){
      const foot=footfall(k);
      const age=ramp(t%18,foot.t,foot.t+.526);
      if(age===0||age===1)continue;
      const [x,y]=point(foot.x,foot.y,foot.z);
      for(let j=0;j<2;j++){
        const r=(.17+(j?1.88:1.51)*age)/h;
        c.beginPath(); c.ellipse(x,y,r,.24*r,0,0,turn);
        stroke(c,ice,.028/h,(1-age)*.617);
      }
      c.beginPath();
      for(let j=0;j<34;j++) {
        const speed=.65+seed(j);
        const dx=(seed(j+235)-.774)*11.12*age;
        const a=(1.711*speed*age-2.327*age*age)*2.01;
        if(a>0) {
          c.moveTo(x+dx/h,y-a/h);
          c.lineTo(x+(dx+.095)/h,y-(a+.14)/h);
        }
      }
      stroke(c,'#e5f2ff',.021/h,.89*(1-age));
    }
  }
  // A wave of light chases the train along the wet lower rail. The wind
  // travels behind the nose, briefly flattening nearby rain into spray.
  if(train>0&&train<1){
    const x0=trainAt(train).x+8;
    for(let i=0;i<85;i++){
      const x=x0-1.83*i,tail=1-i/85;
      if(Math.abs(x)>99)continue;
      light(x,-14,29.8,3.1,i%7?ice:gold,tail*.33);
      light(x,-17,27.1,6.3,'#178aff',tail*.18);
    }
    for(const side of [-1,1]){
      const impact=pulse(x0,40*side,18);
      light(40*side,-19,30.2,21,ice,impact*.66);
      light(40*side,-24,22,23,ice,impact*.26);
    }
    const [px,py]=point(x0,-15.2,32.97);
    const beam=c.createLinearGradient(px,py,px+38/h,py);
    beam.addColorStop(0,'#cdfcff');beam.addColorStop(1,'#467fff00');
    c.beginPath();
    c.moveTo(px,py);c.lineTo(px+38/h,py-4.65/h);c.lineTo(px+38/h,py+3.29/h);c.closePath();
    c.globalAlpha=transit*.25;c.fillStyle=beam;c.fill();
  }
  // Copper contacts arc as the winches lift, twice around the ratchet.
  const torque=pulse(sequence,6.44,.665)+pulse(sequence,8.84,.37)+pulse(sequence,16.45,.253);
  if(torque>.025)for(const sign of [-1,1]){
    const [x,y]=point(sign===1?40.8:-36.7,-10,79.5);
    glow(c,x,y,15/h,gold,.65*torque);
    for(let k=0;k<55;k++){
      const q=(t*1.76+seed(k))%1;
      const a=turn*seed(k+42);
      const r=(5.43+q*seed(k+2)*9)/h;
      const tx=x+r*Math.cos(a),ty=y+r*Math.sin(a)+q*q*5.8/h;
      c.beginPath();c.moveTo(tx,ty);
      c.lineTo(tx-.59*Math.cos(a)/h,ty-(q+.71*Math.sin(a))/h);
      stroke(c,k%4?gold:'#ff5628',.096/h,torque*(1-q));
    }
  }
  rain(c,t,h,night,transit);
  const boom=pulse(sequence,10.298,.113);
  if(boom>.03) {
    c.beginPath();
    for(let i=0;i<72;i++){
      const x=seed(i)*2-1,y=seed(i+749)-.5;
      c.moveTo(x,y);c.lineTo(x-.18*seed(81+i),y+.001);
    }
    stroke(c,'#d4f3ff',.0015,clamp(boom*.23));
  }
}
