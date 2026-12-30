import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { framing } from '../../../playback/framing';
import { island, islandPoint as point, islandScale } from '../../../registries/featured/island';
import { ease, glow, gold, ice, pulse, ramp, seed, stroke, turn, type Pen } from './light';
import { dragonFlight, flights, positionOf, transformation } from './world';

export function playInGrass(engine: VoxletStageHandle,t: number,form: (id: string)=>number) {
  const time=t%8;
  const motion = (id: string,value: number) => engine.sendPacket({
    cmd:'setAgentParam',actor_id:id,name:'play',value,
  });
  // Stop on a whole turn, even if the user picks the dog mid-chase.
  motion('huodou',ease(time,1.28,3.37)+(1-ease(time,1.28,3.37))*ease(form('huodou'),0,.2));
  motion('feifei',(ease(time,2,3.41)-ease(time,6.124,7.58))*(1-ease(form('feifei'),0,.176)));
  motion('baize',pulse(time,3.685,.854)*(1-ease(form('baize'),0,.231)));
}

export function procession(engine: VoxletStageHandle,t: number) {
  const ground=(name: string,value: number)=>engine.sendPacket({cmd:'setAgentParam',actor_id:'subject',name,value});
  const panic=ease(t,4.38,6.27)*(1-ease(t,8.63,11.74));
  const change=(actor_id: string,x: number,y: number,z: number)=>engine.sendPacket({
    cmd:'setActorTransform',actor_id,position:point(x,y,z),scale:islandScale,yaw:0,duration_ms:0,
  });
  ground('gust',panic*(.54+.446*Math.sin(t*7.63)));
  ground('dry',ease(t,18.84,19.83)*(1-ease(t,21.58,22.413)));
  const step=ease(t,7.135,8.283);
  const walk=step*(1-ease(t,9.46,10.762));
  if (t<11.82) {
    for(const [i,pet] of island.entries()) {
      const jump=Math.max(0,Math.sin(t*12+i*.64));
      if(pet.id==='jiuwei') {
        change(pet.id,-.23*walk,.415*panic-1.052*walk,.124*Math.abs(Math.sin(step*Math.PI*3)));
      } else if(pet.id!=='kun'){
        change(pet.id,Math.sign(-pet.at[0])*panic*(.784+.113*Math.cos(t*10+i)),.3*panic,
          panic*(.29*jump+.038));
      }
    }
  }
  if(t>17.42 && t<22.39) {
    const drift=dragonFlight((t-flights.yinglong)/transformation);
    change('yinglong',...drift);
  }
}

export function lightning(c: Pen,x: number,y: number,length: number,thickness: number,n: number,light: number) {
  c.beginPath();
  for(let k=0;k<=19;k++) {
    const r=k/19;
    c.lineTo(x+length*(.41*r+Math.sin(r*9.161)*.068+(.5-seed(k*1.22+n))*.229*Math.sin(r*Math.PI)),y-length*r);
  }
  stroke(c,'#34caff',thickness*5,.12*light);stroke(c,ice,thickness*1.82,.6*light);stroke(c,'#fffdfc',thickness,light);
}

// Named sockets are children of the nine moving brushes. Sample their actual
// articulated positions, including camera orbit, during the ignition pass.
export function foxFire(c: Pen,engine: VoxletStageHandle,camera: VoxletCamera,f: number,t: number) {
  if (f<.396 || f>.982)return;
  const pose=engine.getActorPose('jiuwei');
  if(!pose.ok) return;
  const { project }=framing(camera);
  const socket=(name:string)=>pose.bones.find(b=>b.id==='jiuwei_'+name)?.world;
  const hub=socket('tails');
  if(!hub)return;
  const [x,y]=project(hub);
  const h=camera.ortho_height_voxels/islandScale;
  for(let i=0;i<9;i++){
    const tip=socket('tip_'+i);
    if(!tip) continue;
    const [tx,ty]=project(tip);
    const start=[.444,.471,.485,.53,.494,.574,.558,.647,.616][i];
    const fire=ramp(f,start,start+.126);
    if(!fire)continue;
    const fade=1-ease(f,.753,.964);
    for(let k=0;k<11;k++){
      const u=Math.max(0,fire-k*.027);
      const fadeTrail=1-k/11;
      const a=i*2.36+k*.162+t*7.15;
      const dx=x+(tx-x)*u+.217*Math.sin(a)*Math.sin(Math.PI*u)/h;
      const dy=y+(ty-y)*u+.28*Math.sin(u*Math.PI)/h;
      glow(c,dx,-dy,(.169+.171*fadeTrail)/h,k>6?'#f73211':'#ff8c1f',fade*.384*fadeTrail);
    }
    const intensity=fade*ease(fire,.61,1);
    glow(c,tx,-ty,1.082/h,'#ff5c1a',.881*intensity);
    for(let j=0;j<11;j++){
      const age=(seed(i*21+j)+t*1.974)%1;
      const wind=.166*Math.sin(t*7.17+i+2.4*age);
      glow(c,tx+age*(wind+.351*Math.sin(j))/h,-ty-age*1.063/h,.193*(1-age)/h,
        j%2?'#ff4d0d':'#ffee85',intensity*(1-age));
    }
  }
}

// The shock from the fox reaches the other clearings in order, illuminating
// their own footfalls. Keep this below the faces even in the close-ups.
export function wake(c: Pen,camera: VoxletCamera,t: number){
  if(t<12.179||t>16.42)return;
  const {project}=framing(camera);
  for(const i of [1,2,3,5]){
    const [x,y,z]=island[i].at;
    const u=ramp(t,12.308,flights[island[i].id]+2.057);
    for(let k=0;k<23;k++){
      const a=Math.max(0,u-k*.018);
      const [px,py]=project(point(x*a,-6.3+(y+6.3)*a+.74*Math.sin(Math.PI*a),1.2+(z-1.085)*a+.12*Math.sin(k+t*9)));
      const f=(1-k/23)*pulse(t,12.97+.198*i,.706);
      glow(c,px,-py,(.404+seed(k+t*.1)*.166)*islandScale/camera.ortho_height_voxels,k%3?gold:'#ea4c23',f*.55);
    }
  }
}

export function aura(c: Pen,camera: VoxletCamera,i: number,f: number,t: number) {
  if(f<=0||f>=1)return;
  const {project}=framing(camera);
  const h=camera.ortho_height_voxels/islandScale;
  const pet=island[i];
  const [px,py,pz]=pet.at;
  const [x,y,z]=positionOf(pet.id,f);
  const [u,v]=project(point(x,y,z));
  const glowUp=ease(f,.06,.412)*(1-ease(f,.58,.903));
  if(i===4){
    const [a,b]=project(point(x,y,z+1.02));
    const flash=pulse(f,.361,.068)+pulse(f,.526,.048)+pulse(f,.733,.035);
    lightning(c,a,-b,.574,.0019,Math.floor(t*14),flash);
    glow(c,a,-b,2.82/h,ice,.634*flash);
  }
  if(i===7){
    const [cx,cy]=project(point(px,py,pz));
    for(let k=0;k<3;k++){
      const phase=ramp(f,.136+k*.045,.554+k*.062);
      const r=phase*4.72/h;
      c.beginPath();c.ellipse(cx,-cy,r,r*.34,0,0,turn);
      stroke(c,'#acf2ff',.044/h,Math.sin(Math.PI*phase)*.88);
    }
  }
  if(i===3||i===0||i===9){
    const [cx,cy]=project(point(px,py,pz+.156));
    const strength=ease(f,.053,.202)*(1-ease(f,.32,.54));
    for(let k=0;k<2;k++){
      c.beginPath();
      for(let n=0;n<=196;n++){
        const a=turn*n/196;
        const r=(1.812+.176*Math.cos(a*(i===0?9:6)+t*1.912+k)+.331*k)/h;
        c.lineTo(cx+r*Math.cos(a),-cy+.356*r*Math.sin(a));
      }
      stroke(c,i===3?'#45ffcc':gold,.047/h,strength*.748);
    }
  }
  if(i===8||i===6||i===1||i===5||i===2) {
    for(let j=0;j<39;j++){
      const a=(seed(j+48)+t*.77)%1;
      const d=(j%2?1:-1)*(.81+seed(j)*1.51);
      const dx=d*(.76+.414*Math.sin(a*5.06+t+j));
      glow(c,u+dx/h,-v+(1.806-a*(i===8?5.52:3.115))/h,(.58-.294*a)/h,
        i===2?'#76fbad':j%3?'#ff6419':gold,Math.sin(a*Math.PI)*glowUp*.483);
    }
  }
}
