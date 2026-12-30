import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, flame } from './acting.mjs';
import { breathe, brush, eyes, touch } from './fox.mjs';

export function cub(scene, plate) {
  const rig=carving(scene,plate);
  const { bone,coat }=rig;
  bone('root',undefined,[354,764,0]);
  const chest=bone('bib','root',[357,716,0]);
  const headAt=[374,630,-3];
  const head=bone('head','bib',headAt);
  const reach=q=>beat(q,.221,.054)+.89*beat(q,.725,.064);
  const gather=q=>beat(q,.145,.037)+beat(q,.644,.034);
  chest.animate(80,q=>trs([.61*reach(q)-.21*gather(q),0,.22*Math.sin(3*tau*q)+.22*reach(q)],1,-1.4*reach(q),across));
  head.animate(120,q=>trs([.35*reach(q),0,.22*Math.sin(2*tau*q)],1,
    3.1*Math.sin(tau*q)-5.8*reach(q)+2.3*beat(q,.45,.045),across));

  const {paint:eye,close}=eyes(scene,rig,head,headAt,[
    [377,579,24,23,-.04,rig.swatch(343,557,9,12)],[432,566,11,20,.32,rig.swatch(416,566,6,9)],
  ],[1050,3650,3960,6850]);

  // Short, triangular side tufts belong to the face. The much taller ears
  // hinge at the dark notch, with a separate follow-through after the tap.
  coat('head',[284,590,307,579,316,565,321,542,292,520,327,526,338,515,363,496,398,509,
    434,537,460,568,457,605,436,621,405,635,376,637,336,632,282,615],
    [[363,561,-3.2],[428,591,-9.2],[431,541,-3.4],[306,584,-3.5]],7,{step:1,eye});
  close();
  const left=bone('left_ear','head',[318,550,-3.5]);
  const right=bone('right_ear','head',[399,521,.1]);
  coat('left_ear',[255,461,289,463,351,516,341,570,308,597,267,583],-3.5,2.8,{step:1});
  coat('right_ear',[346,534,381,449,430,443,429,535,405,553],.1,2.8,{step:1});
  blend(scene,left,[318,550,-3.5],[318,557,-3.5],[298,508,-3.5]);
  blend(scene,right,[399,521,.1],[399,528,.1],[405,491,.1]);
  const flick=q=>beat(q,.451,.021)-.48*beat(q,.48,.025);
  left.animate(160,q=>trs(undefined,1,3*Math.sin(q*tau*3)-16*flick(q),across));
  right.animate(160,q=>trs(undefined,1,-2.6*Math.sin(q*tau*2)+11*flick(1-q),across));

  const pendant=bone('bell','bib',[407,641,-7.8]);
  coat('bell',[396,642,410,632,423,643,428,659,420,674,400,674,395,656],-7.8,1.46,{step:1});
  pendant.animate(96,q=>trs(undefined,1,5*Math.sin(q*tau*4)+11*reach(q-.037),across));
  const paw=rig.socket('paw','bib',[411,661,1]);
  const hinge=[457,637,-2.8];
  const wrist=bone('wrist',paw.key,hinge);
  blend(scene,wrist,hinge,[434,657,-2.8],[469,623,-2.8]);
  coat('wrist',[410,637,429,630,478,583,515,592,514,635,453,678,423,688,404,672],
    [[410,665,1.2],[486,620,-3.5]],2.4,{step:1});
  rig.socket('pad',wrist.key,[484,616,-5.1]);
  paw.animate(160,q=>trs([.32*reach(q),0,.13*reach(q)],1,
    -10.5*reach(q)+7*gather(q)+2.1*Math.sin(q*tau*3),across));
  wrist.animate(160,q=>trs(undefined,1,12*gather(q-.022)-13*reach(q-.012)+
    6.7*reach(q-.065)+3.2*Math.sin(q*tau*3-.56),across));

  coat('bib',[303,665,328,628,394,617,428,634,426,682,405,707,380,721,346,703,326,693],
    [[339,654,-2],[399,675,-3.6]],4.4,{step:1});
  const support=bone('foreleg','root',[403,754,-4]);
  blend(scene,support,[403,754,-4],[396,742,-4],[371,690,-3]);
  support.animate(80,q=>trs([.34*reach(q),0,.13*Math.sin(3*tau*q)],1));
  coat('foreleg',[343,683,385,679,405,704,411,733,434,750,434,771,383,773,370,753],
    [[370,693,-2],[403,756,-4]],2.6,{step:1});
  coat('root',[263,724,287,682,349,631,392,632,432,678,433,737,449,751,450,764,
    418,766,380,751,358,774,306,776,287,766],
    [[324,704,-.6],[330,758,-4.2],[432,748,4.2]],5.6,{step:1});

  const tails=[
    [161,546,263,550,274,586,304,627,312,685,281,713,272,687,262,657,250,640,226,622,205,614],
    [114,608,214,614,258,650,298,707,281,738,262,715,234,696,206,685,165,680,119,667],
    [124,695,221,669,279,703,301,734,261,757,202,760,139,704],
  ];
  const bends=[[263,624,3.2],[232,656,2.7],[218,721,2]];
  const tips=[[175,558,3.2],[127,637,2.7],[139,705,2]];
  tails.forEach((outline,i)=>brush(scene,rig,[285,723,3],bends[i],tips[i],outline,i,false));
  flame(rig,false);
  touch(scene);
  breathe(scene,false);
  return scene.source;
}
