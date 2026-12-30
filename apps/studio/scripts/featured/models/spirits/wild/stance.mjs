import { trs, bead, sweep, tau } from '../../surface.mjs';
import { animal, carve, sides, ivory } from './sculpt.mjs';

// The paws stay planted while the shoulder girdle and haunches change shape.
// The shared root handles the airborne portion, compression and landing.
export function stance(scene, pet, { turn, lift, shoulder, hip, neck, skull, cadence, rear, hat }) {
  const { id, yaw } = pet;
  const rig=animal(scene,pet);
  const { base,root,child,grow }=rig;
  // Each interlude lives under a separate driver, so an animal can finish
  // a gesture without advancing its evolution parameter.
  if(id==='huodou') {
    base.drive('play',Array.from({length:37},(_,i)=>{
      const t=i/36,a=Math.PI*2*t, stride=Math.max(0,Math.sin(a*1.5));
      return [t,trs([.534*Math.sin(a),.49*(1-Math.cos(a)),.23*stride], [1,1,1-.083*Math.sin(a*4)],t*360)];
    }));
  } else if(id==='feifei') {
    base.drive('play',[[0,trs()],[.28,trs([0,0,0],[1,1,.82])],
      [.84,trs([.016,.028,.323],[1,1.172,.694],-36,[0,1,0])],
      [1,trs([.15,0,.267],[1,1.172,.644],-35,[0,1,0])]]);
  } else {
    base.drive('play',[[0,trs()],[1,trs([0,0,0],[1,1,.932],-12)]]);
  }
  bead(root,[0,0,.15],.022,'5f3317');
  const pose=(z,s,h,a,x=0,y=0)=>trs([x,y,z],[s,s,h],yaw+a);
  root.drive(id,[
    [0,pose(0,1,1,0)], [.105,pose(.045,1,1.04,-3)], [.23,pose(-.02,1.09,.74,7)],
    [.31,pose(.64,.94,1.11,5)], [.46,pose(lift*.88,1,1,turn*.65,.16,-.17)],
    [.57,pose(lift,1,1,turn,.2,-.22)], [.67,pose(lift-.08,1,1,turn*.86,.2,-.22)],
    [.79,pose(.11,1,1,turn*.48)], [.82,pose(-.05,1.05,.89,turn*.39)],
    [.91,pose(.025,1,1.027,turn*.35)], [1,pose(0,1,1,turn*.35)],
  ]);
  const trunk=child('trunk',root);
  trunk.animate(96,t=>trs([0,0,.024*Math.sin(tau*t*cadence)], [1+.024*Math.sin(tau*t*cadence),1,1]));
  const collar=child('neck',trunk,neck);
  bead(collar,[0,0,0],.015,'5f3317');
  grow(collar,trs(skull.map((v,i)=>v-neck[i]),hat));
  const head=child('head',collar);
  head.animate(128,t=>{
    const sniff=Math.sin(tau*t*cadence+.86);
    return trs([.038*Math.sin(t*tau*2),-.027*sniff,.046*sniff],1,
      5*Math.sin(tau*t*2)+4*Math.sin(tau*t*3+.4)+rear,[0,.36,.932952]);
  });
  function legs(main,tip=ivory,claw) {
    for(const s of sides) for(const hind of [false,true]){
      const leg=child((hind?'hind':'fore')+(s<0?'L':'R'),root);
      const [x,y,z,span,offset]=hind?hip:shoulder;
      const step=(s===-1)!==hind;
      const px=x*s,py=y+(step?-.08:.05);
      const cx=span*s,cy=offset+(step?-.23:.14);
      if(id==='huodou'){
        leg.drive('play',Array.from({length:49},(_,i)=>{
          const t=i/48,cycle=tau*t*4+(step?0:Math.PI);
          const w=Math.sin(t*Math.PI);
          return [t,trs([0,.264*w*Math.cos(cycle),.266*w*Math.max(0,Math.sin(cycle))])];
        }));
      }else if(id==='feifei'&&!hind){
        leg.drive('play',[[0,trs()],[1,trs([-.235,-.361,.081],1,-34,[1,0,0])]]);
      }
      const thigh=hind?-.16:.057;
      const fill=([a,b,h],t)=>t<.355?tip:typeof main==='function'?main([a,b,h],t):main;
      carve(leg,[[.019,.04,py-.15,py,px],[.035,.212,py-.35,py+.16,px],[.14,.247,py-.365,py+.19,px],
        [.255,.2,py-.26,py+.205,px],[.415,.192,py-.18,py+.22,px],[.63,hind?.343:.218,py-.18+thigh,py+.288,px],
        [.86,hind?.308:.24,py-.21+thigh,py+.244,px*.95],[1.03,.101,py-.136,py+.11,px*.91]],
      fill,.047,[[.017,.055,cy-.19,cy,cx],[.035,.305,cy-.45,cy+.25,cx],[.196,.344,cy-.485,cy+.255,cx],
        [.355,.275,cy-.34,cy+.21,cx],[z*.325,.175,cy-.13,cy+.24,cx],[z*.55,.247,cy+(hind?.03:-.22),cy+(hind?.52:.245),cx*.96],
        [z*.84,.4,cy+(hind?-.63:-.245),cy+.263,cx*.9],[z,.221,cy-.282,cy+.23,cx*.69]]);
      const digits=child((hind?'heel':'toe')+s,leg,[px,py,.086]);
      grow(digits,trs([cx-px,cy-py,.062],1.39));
      for (let i=-1;i<=1;i++) {
        const c=i*.122;
        const front=-.323+.046*Math.abs(i);
        sweep(digits,[[c,front+.159,.061,.073],[c,front,.034,.09],[c,front-.053,.023,.029]],tip,.042,[0,0,1]);
        if(claw)sweep(digits,[[c,front-.034,.013,.04],[c,front-.106,-.039,.009]],claw,.027,[0,0,1]);
      }
    }
  }
  return {...rig, trunk,head,collar,legs};
}

export function ears(rig,head,{rim, base, pink, width, height, tip}) {
  for(const s of sides){
    const ear=rig.child('ear'+s,head,[s*width,.006,.436]);
    ear.animate(104,t=>{
      const flick= Math.max(0,Math.cos(t*tau*3+s))**26;
      return trs([0,0,0],1,s*(4*Math.sin(t*tau*2)+19*flick),[0,1,0]);
    });
    const levels=[[0,.3,-.29,.247,0],[.24,.34,-.278,.219,.05],[.53,.25,-.218,.173,.114],
      [.85,.114,-.102,.066,.251],[1,.014,-.047,.003,.298]];
    carve(ear,levels.map(([h,w,f,b,x])=>[h*height,w,f,b,x*s]),([x,y,z],t)=>
      t>.82?tip:y<-.02?rim:base,.038);
    carve(ear,[[.155,.184,-.306,-.248,0],[height*.387,.21,-.29,-.231,s*.071],
      [height*.649,.125,-.194,-.139,s*.155],[height*.83,.009,-.116,-.072,s*.246]],pink,.036);
    for(const [x,h] of [[-.1,.39],[.013,.485],[.14,.316]])sweep(ear,[[s*x,-.29,.067,.092],
      [s*(x+.037),-.329,.214,.081],[s*(x-.021),-.284,h,.008]],ivory,.039);
  }
}
