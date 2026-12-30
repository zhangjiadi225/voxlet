import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, flame, gaze } from './acting.mjs';

export function cub(scene, plate) {
  const rig=carving(scene,plate);
  const { bone,coat }=rig;
  bone('root',undefined,[354,764,0]);
  const chest=bone('bib','root',[357,716,0]);
  const headAt=[374,630,-3];
  const head=bone('head','bib',headAt);
  const reach=q=>beat(q,.218,.055)+beat(q,.72,.058);
  chest.animate(80,q=>trs([.36*reach(q),0,.14*Math.sin(3*tau*q)],1,-1.4*reach(q),across));
  head.animate(120,q=>trs([.35*reach(q),0,.22*Math.sin(2*tau*q)],1,
    3.1*Math.sin(tau*q)-5.8*reach(q)+2.3*beat(q,.45,.045),across));

  const eye=gaze(rig,head,headAt,[
    [377,579,24,23,-.04,'ffddbe'],[432,566,11,20,.32,'f1d7c5'],
  ],[1.05,3.65,3.96,6.85]);

  // Short, triangular side tufts belong to the face. The much taller ears
  // hinge at the dark notch, with a separate follow-through after the tap.
  coat('head',[284,590,307,579,316,565,321,542,292,520,327,526,338,515,363,496,398,509,
    434,537,460,568,457,605,436,621,405,635,376,637,336,632,282,615],
    [[363,561,-3.2],[428,591,-9.2],[431,541,-3.4],[306,584,-3.5]],7,{step:1,eye});
  const left=bone('left_ear','head',[318,550,-3.5]);
  const right=bone('right_ear','head',[399,521,.1]);
  coat('left_ear',[255,461,289,463,351,516,341,570,308,597,267,583],-3.5,2.8,{step:1});
  coat('right_ear',[346,534,381,449,430,443,429,535,405,553],.1,2.8,{step:1});
  const flick=q=>beat(q,.451,.021)-.48*beat(q,.48,.025);
  left.animate(160,q=>trs(undefined,1,3*Math.sin(q*tau*3)-16*flick(q),across));
  right.animate(160,q=>trs(undefined,1,-2.6*Math.sin(q*tau*2)+11*flick(1-q),across));

  const pendant=bone('bell','bib',[407,641,-7.8]);
  coat('bell',[396,642,410,632,423,643,428,659,420,674,400,674,395,656],-7.8,1.46,{step:1});
  pendant.animate(96,q=>trs(undefined,1,5*Math.sin(q*tau*4)+11*reach(q-.037),across));
  const paw=bone('paw','bib',[411,661,1]);
  coat('paw',[410,637,429,630,478,583,515,592,514,635,453,678,423,688,404,672],
    [[410,665,1.2],[486,620,-3.5]],2.4,{step:1});
  bone('pad','paw',[484,616,-5.1]);
  paw.animate(144,q=>trs([.2*reach(q),0,.14*reach(q)],1,
    -16*reach(q)+4*reach(q+.099)+3.2*Math.sin(q*tau*3),across));

  coat('bib',[303,665,328,628,394,617,428,634,426,682,405,707,380,721,346,703,326,693],
    [[339,654,-2],[399,675,-3.6]],4.4,{step:1});
  bone('foreleg','root',[378,693,-3]);
  coat('foreleg',[343,683,385,679,405,704,411,733,434,750,434,771,383,773,370,753],
    [[370,693,-2],[403,756,-4]],2.6,{step:1});
  coat('root',[263,724,287,682,349,631,392,632,432,678,433,737,449,751,450,764,
    418,766,380,751,358,774,306,776,287,766],
    [[324,704,-.6],[330,758,-4.2],[432,748,4.2]],5.6,{step:1});

  const tails=[
    [161,546,263,550,274,586,304,627,312,685,280,736,242,681,201,623],
    [114,608,214,614,258,650,298,707,285,744,167,684,119,667],
    [124,695,221,669,279,703,301,734,261,757,202,760,139,704],
  ];
  tails.forEach((outline,i)=>{
    const brush=bone('tail_'+i,'root',[285,723,3]);
    coat(brush.key,outline,[[286,717,3],[185,600,[3.2,2.7,2][i]]],3.78,{step:1});
    brush.animate(96,q=>trs(undefined,1,3.7*Math.sin(tau*q*2-i*.25),across));
  });
  flame(rig,false);
  return scene.source;
}
