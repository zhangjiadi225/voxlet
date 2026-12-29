import init,* as wasm from '@voxlet/web-full/wasm';
import binary from '@voxlet/web-full/wasm/voxlet_ffi_bg.wasm?url';
import { authorEntity, projectWorld, stepObserved, VoxletEffects, type VoxletHostPacket } from '@voxlet/web-full/runtime';
import { imageUrl } from '../../story/assets';
import { lanternGlow } from '../light';
import { motionScene } from '../index';
import { runner } from './runner';
import { ease, mix, rhythm, travel } from './gait';
import { duration, type Clip } from '../timing';

// One scene stays loaded for all four clips. Translate the actor by the
// integral of the cadence, then follow with the camera. A road marker and
// a planted shoe move by the same distance between adjacent frames.
class Take {
  clip:Clip='rest';
  ms=duration.rest-1060;
  origin=0;
  running=true;
  private cue?:{from:number;to:number;elapsed:number};
  get beat() {return rhythm(this.clip,Math.round(this.ms));}
  get x() {return (this.origin+this.beat.distance)/runner.unit;}
  advance(dt:number){
    if(this.cue){
      // A manual restart can interrupt the breath on any frame. Pass
      // through its nearest neutral pose before the first knee bend.
      const cue=this.cue;
      cue.elapsed+=dt;
      this.ms=mix(cue.from,cue.to,ease(cue.elapsed,0,160));
      if(cue.elapsed<160)return;
      this.cue=undefined;
      this.ms=duration.rest;
      dt=cue.elapsed-160;
    }
    this.ms+=dt;
    while(this.ms>=duration[this.clip]){
      this.ms-=duration[this.clip];
      if(this.clip==='start'||this.clip==='run'){
        this.origin+=this.clip==='start'?travel/2:travel;
        this.clip=this.running?'run':'stop';
      }else{
        if(this.clip==='stop')this.origin+=travel/2;
        this.clip=this.running?'start':'rest';
      }
    }
  }
  toggle(){
    this.running=!this.running;
    if(this.clip==='rest'){
      const half=duration.rest/2;
      this.cue=this.running?{from:this.ms,to:Math.round(this.ms/half)*half,elapsed:0}:undefined;
    }
  }
}

function road(light:VoxletEffects,x:number,y:number,s:number,distance:number){
  const noise=(n:number)=>Math.abs(Math.sin(n*391.57)*39831.4)%1;
  const w=light.width;
  const tile=9.6;
  const first=Math.floor((distance-x/s)/tile);
  const last=Math.ceil((distance+(w-x)/s)/tile);
  light.ellipse(w*.5,y+s*2,w*.72,s*9,{color:0x94607a,depth:.99,alpha:.24,falloff:2});
  for(let i=first;i<=last;i++){
    const u=x+(tile*i-distance)*s;
    const alpha=.45+.54*noise(i+28);
    light.rect(u+s*tile/2,y+s*.57,(tile-.11)*s,1.15*s,{color:0x705675,depth:.985,alpha:.52});
    light.rect(u+s*tile/2,y,(tile-.14)*s,.22*s,{color:0xffbe74,depth:.98,alpha});
    for(let j=0;j<5;j++){
      const seed=7*i+j;
      const a=u+noise(seed)*tile*s,b=y+s*(.33+Math.floor(noise(seed+1)*6)*.37);
      light.rect(a,b,(.34+noise(seed+5)*2.4)*s,.26*s,{color:j%2?0xf08b43:0xffe2a8,depth:.98,alpha:alpha*(.34+.44*noise(seed+35))});
    }
    if(i%3===0){
      light.ellipse(u,y,s*8,s*4.3,{color:0xff8a38,depth:.98,alpha:.58,falloff:2});
      light.rect(u,y,.74*s,.43*s,{color:0xffefb8,depth:.97,alpha:1});
    }
  }
  for(let i=0;i<65;i++){
    const q=(noise(i+46)*(w+s*10)-distance*.17*s)%(w+s*10);
    const a=(q<0?q+w+s*10:q)-s*5;
    const b=y-s*(1+noise(i+27)**2*42),r=s*(.055+.18*noise(i+95));
    light.rect(a,b,r,r,{color:0xffda90,depth:.985,alpha:.31+.49*noise(i)});
  }
  light.ellipse(x,y,15*s,1.7*s,{color:0x120e2e,depth:.94,alpha:.86,falloff:1.8});
}

export async function playback(){
  const canvas=document.querySelector('canvas')!;
  const toolbar=document.querySelector('nav')!;
  const status=document.querySelector('p')!;
  canvas.setAttribute('aria-label','星桥信使 · 站立、起跑、交替跑步、收步');
  document.querySelector('main')!.classList.add('motion');
  const image=new Image();
  image.src=imageUrl('courier');
  await Promise.all([init({module_or_path:binary}),image.decode()]);
  const {files}=authorEntity(wasm,motionScene(image));
  const engine=await wasm.WasmVoxletEngine.createOnCanvas(canvas,1);
  const bytes = files.get('scene.vxc')!;
  engine.loadVxc(bytes);
  if (import.meta.env.DEV && new URLSearchParams(location.search).has('director')) {
    const button = document.createElement('button');
    button.id = 'export-stride';
    button.textContent = '导出兼容画格';
    button.onclick = async () => {
      button.disabled = true;
      button.textContent = '正在逐帧渲染';
      try {
        const { exportStride } = await import('../sheet');
        await exportStride(bytes);
        button.textContent = '导出兼容画格';
      } catch (error) {
        button.textContent = '导出失败，重试';
        console.error(error);
      } finally { button.disabled = false; }
    };
    canvas.parentElement!.append(button);
  }
  const send=(command:VoxletHostPacket)=>engine.sendPacket(JSON.stringify(command));
  send({cmd:'setRenderStyle',transparent_bg:true,sprite_lighting:0,parallax_strength:0,dof_strength:0});
  send({cmd:'setSurfelStyle',outline:false,lod_bias:1,use_compute_skin:true});
  let take=new Take(),paused=false,slow=false,ticket=0,last=0;
  let light:VoxletEffects;
  function draw(){
    const {x,clip}=take;
    const ms=Math.round(take.ms);
    const w=canvas.width,h=canvas.height;
    const span=Math.max(w<h?80:73,70*h/w);
    const s=h/span;
    const narrow=Math.max(0,Math.min(1,(1.14-w/h)/.32));
    const lead=mix(5.4,-6.2,narrow)-mix(7,2,narrow)*take.beat.intensity;
    const center=29.3;
    const sx=w*.5-lead*s,sy=h*.5+center*s;
    send({cmd:'setActorTransform',actor_id:'keeper',position:[x,0,0],yaw:0,scale:1,duration_ms:0});
    send({cmd:'seekActorTimeMs',actor_id:'keeper',clip_id:clip,time_ms:ms});
    send({cmd:'setCamera',target:[x+lead,0,center],yaw_rad:0,pitch_rad:0,ortho_height_voxels:span});
    light.clear();
    road(light,sx,sy,s,x);
    stepObserved(engine,0,frame=>{
      lanternGlow(frame,light,'keeper',s,.66);
      const wick=frame.actors[0]?.bones.find(b=>b.id==='wick');
      const pos=wick&&projectWorld(frame,wick.position);
      if(pos)light.ellipse(pos[0]*w,sy,7*s,1.18*s,{color:0xffad57,alpha:.38,falloff:1.9,depth:.96});
      return light;
    });
    canvas.dataset.clip=clip;
  }
  function resize(){
    const ratio=Math.min(devicePixelRatio,1920/Math.max(innerWidth,innerHeight));
    canvas.width=Math.round(innerWidth*ratio);
    canvas.height=Math.round(innerHeight*ratio);
    light=new VoxletEffects(canvas.width,canvas.height);
    engine.resize(canvas.width,canvas.height);
    draw();
  }
  const button=(fn:()=>void)=>{
    const b=document.createElement('button');
    b.onclick=()=>{fn();last=0;state();draw();};
    toolbar.append(b);
    return b;
  };
  const replay=button(()=>{take=new Take();paused=false;});
  const toggle=button(()=>{take.toggle();paused=false;});
  const pause=button(()=>{paused=!paused;});
  const speed=button(()=>{slow=!slow;});
  function state(){
    replay.textContent='重播';
    toggle.textContent=take.running?'收步':'起跑';
    pause.textContent=paused?'继续':'暂停';
    speed.textContent='慢放';
    speed.setAttribute('aria-pressed',String(slow));
  }
  function tick(now:number){
    if(!paused&&last&&now>last){
      take.advance(Math.min(80,now-last)*(slow?.3:1));
      draw();
    }
    last=now;
    ticket=requestAnimationFrame(tick);
  }
  window.onkeydown=e=>{
    if(e.code==='Space'&&!(e.target instanceof HTMLButtonElement)){e.preventDefault();pause.click();}
  };
  window.addEventListener('resize',resize);
  window.addEventListener('pagehide',event=>{
    if(!event.persisted){window.removeEventListener('resize',resize);cancelAnimationFrame(ticket);engine.free();}
  });
  resize();
  state();
  status.hidden=true;
  ticket=requestAnimationFrame(tick);
}
