import { clamp,direction,end,hello,shots } from './shots';

// Story time stops at the greeting. Ambient motion keeps its own clock.
export class Transport {
  ms=0;
  paused=false;
  private goal=0;
  private catchUp=1;
  constructor(private wake:()=>void){}
  get running(){return !this.paused&&this.goal!==this.ms;}
  get complete(){return this.ms>=end;}
  seek(ms:number){
    this.goal=this.ms=clamp(ms,0,end);
    this.paused=true;
    this.wake();
  }
  move(index:number){
    this.seek(shots[index].ms);
    this.paused=false;
  }
  step(delta:number){
    if(delta>0&&this.running)return;
    this.goal=delta>0?(this.ms<hello?hello:end):(this.ms>hello?hello:0);
    this.catchUp=delta<0?Math.max(1,(this.ms-this.goal)/2400):1;
    this.paused=false;
    this.wake();
  }
  toggle(){
    if(this.running){this.paused=true;return;}
    if(this.goal!==this.ms){this.paused=false;this.wake();return;}
    if(this.complete)this.move(0);
    else this.step(1);
  }
  advance(dt:number,reduced:boolean){
    if(!this.running)return;
    const distance=this.goal-this.ms;
    this.ms+=reduced?distance:Math.sign(distance)*Math.min(Math.abs(distance),dt*direction.tempo*this.catchUp);
  }
}
