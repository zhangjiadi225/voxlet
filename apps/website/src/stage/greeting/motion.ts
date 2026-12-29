import { local, type Cast, type Pose } from '../parts';
import { clamp, ease, mix, type Point } from '../../story/curves';
import direction from '../../story/direction.json';
import { breadth, fingers, gazeRadius, gazeSpan, rollFrames } from './art';
import { blink, lidFrame } from './blink';
import { smileFrame } from './smile';
import { beats } from './timing';

// Local time starts when she notices a visitor. Negative time is idle.
type Acting={ms:number;time:number;pointer:Point;reduced:boolean;holding?:boolean;weight?:number;coil?:number};

// One broad wave and a smaller answer. Sample the same arc a little
// later at the wrist and fingertips so the arm can lead each reversal.
function wave(t:number){
  return -ease(605,855,t)+1.85*ease(855,1110,t)-1.52*ease(1110,1350,t)
    +1.02*ease(1350,1570,t)-.35*ease(1570,1810,t);
}

function expression(cast:Cast,face:Pose,f:Acting,clock:number){
  const t=f.ms,offer=t-beats.hold;
  const notice=ease(50,280,t);
  const follow=ease(550,1100,t)*(1-ease(0,280,offer));
  const down=ease(90,510,offer)*(1-ease(810,1400,offer));
  const gazeAt=(v:number)=>gazeRadius+Math.round(clamp(v*direction.look,-1,1)*gazeRadius);
  const glance=ease(2090,2450,t)*(1-ease(2530,2690,t));
  const curiosity=1-ease(-300,60,t);
  const x=mix(-.7,0,notice)-.84*(f.coil??0)+(.54*curiosity+.42*follow)*f.pointer[0]-down-glance*.9;
  const y=mix(.36,0,notice)+.94*(f.coil??0)+(.39*curiosity+.42*follow)*f.pointer[1]+down-glance*.82;
  const gaze=gazeAt(y)*gazeSpan+gazeAt(x);
  // Keep the unscripted blinks out of the recognition and hand-off beats.
  const idle=f.holding?1:1-ease(-360,-30,t)+ease(beats.hold-350,beats.hold,t)*(1-ease(0,170,offer));
  const shut=f.reduced?0:Math.max(blink(t-410),blink(offer-315),idle*blink(clock%3970-2520));
  const cheeks=ease(595,1370,t)-.58*ease(1680,2590,t)-.42*ease(0,280,offer);
  const lid=lidFrame(shut,cheeks);
  for(const side of [0,1]){
    cast.put('eye_'+side,local(face,side?608:448,side?347:324,0,1,gaze));
    if(lid>=0)cast.put('lid_'+side,local(face,side?655:500,side?396:375,0,1,lid));
    const time=t-42*side;
    const lift=ease(160,610,time)-ease(640,1190,time)-.42*down;
    cast.put('brow_'+side,local(face,side?660:518,(side?319:301)-2.4*lift,(side?5:-5)*lift));
  }
  cast.put('smile',local(face,565,467,0,1,smileFrame(t-beats.wave,offer)));
}

function gesture(cast:Cast,body:Pose,t:number,offer:number,nod:number){
  const amp=direction.reach;
  const lift=ease(0,855,t);
  const settle=ease(1260,1830,t);
  const invite=ease(45,825,offer);
  const upper=cast.put('sleeve',local(body,365,611,-4-3*lift+3*settle+1.5*wave(t+50)));
  const elbow=local(upper,-182,135);
  const angle=mix(118,-4,lift)+7*settle+amp*(13*wave(t)-18*invite);
  const cuff=cast.put('cuff',local(elbow,21*(1-lift)+7*nod,13*(1-lift)+17*settle,angle));
  const wrist=local(cuff,-22,-149);

  // Both drawings turn through the same angle and pivot in profile.
  const turn=505, cupAt=475;
  if(t<turn){
    const profile=ease(325,turn,t);
    const rise=ease(0,turn,t);
    cast.put('chin_hand',local(wrist,4*(1-profile),6,mix(-21,-29,rise),
      mix(1,.89,rise),Math.round(profile*rollFrames)));
  }else if(offer<cupAt){
    const front=ease(turn,785,t);
    const flip=ease(50,cupAt,offer);
    const facing=front*(1-ease(155,cupAt,offer));
    const roll=mix(-29,4,front)+12*settle+amp*11*wave(t-63);
    const palm=cast.put('wave',local(wrist,0,6,mix(roll,-67-angle,flip),
      (.76+.24*front)*(1-.24*flip),Math.round((1-facing)*rollFrames)));
    for(const [i,[id,,[x,y]]] of fingers.entries()){
      const spread=ease(turn+14*i,815+14*i,t)*(1-flip);
      const curl=(1-spread)*(i===4?-39:45-i*11);
      const trail=(wave(t-94-6*i)-wave(t-63))*5*amp;
      const knuckle=(x-150)*breadth(facing)*mix(.68,1,facing);
      cast.put('digit_'+id,local(palm,knuckle,y-598,curl+trail,.43+.57*spread));
    }
  }else{
    const cup=ease(cupAt,675,offer);
    cast.put('offer',local(wrist,0,5,-angle+7*(1-invite),.84+.1*cup,Math.round((1-cup)*6)));
  }
  return local(wrist,-49,-116-24*ease(575,905,offer),-angle+32);
}

export function greet(cast:Cast,mark:Pose,f:Acting){
  const t=f.ms,clock=f.reduced?0:f.time;
  const offer=t-beats.hold,arm=t-beats.wave;
  const breath=Math.sin(clock/685)*(1-.67*ease(0,1350,offer));
  const attention=ease(190,860,t);
  const dip=ease(190,400,t)-ease(400,720,t);
  const brighten=(ms:number)=>ease(10,580,ms)-.52*ease(810,1730,ms);
  const joy=brighten(arm);
  const nod=ease(80,475,offer)-ease(475,1030,offer);

  // Lean around the elbow on the sill. The planted arm stays in contact
  // while the head lifts, the shoulder turns and the free arm unfolds.
  const lean=1.1*(1-attention)-1.55*joy+nod*1.25;
  const support=local(mark,190,-115,lean);
  const torso=cast.put('girl',local(support,-190,115));
  const body=local(torso,-562,-846);
  cast.put('window_tail',local(body,690,785,-76+4*Math.sin(clock/770)+2*wave(arm-120),.86));
  cast.put('rest_arm',local(body,752,731,.25*breath-.35*lean,1.01));
  // The torso already carries the head through the lean. Keep the extra
  // neck motion small, especially at the tips of the horns.
  const tilt=2.4-4.2*attention+3.2*joy+.6*dip+1.4*nod
    +(f.holding?1.5-3*ease(0,55,f.weight??0):0);
  const head=cast.put('face',local(body,541-21*(1-attention)-2*joy-6*nod+breath,
    505+15*(1-attention)+3*dip-1.5*joy+8.5*nod+1.2*breath,
    direction.tilt*tilt+.18*breath));
  const face=local(head,-544,-505);
  const lag=.45*(attention-ease(310,980,t)+.5*(joy-brighten(arm-150)));
  cast.put('horn_left',local(face,519,155));
  cast.put('horn_right',local(face,712,198));
  cast.put('ribbon',local(face,423,175,1.7*breath+8*lag));
  cast.put('ear',local(face,418,371,6*Math.sin(ease(180,790,t)*Math.PI*2)+breath));
  cast.put('lock',local(face,432,370,1.65*Math.sin(clock/546)-6*lag));
  expression(cast,face,f,clock);
  const spark=gesture(cast,body,arm,offer,nod);
  return {spark,glow:ease(beats.light-125,beats.light+150,t)};
}
