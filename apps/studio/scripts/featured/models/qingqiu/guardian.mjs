import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, flame } from './acting.mjs';
import { breathe, eyes } from './fox.mjs';
import { plumes } from './plumes.mjs';

export function guardian(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[1082,764,0]);
  const shoulder=bone('shoulders','root',[997,447,0]);
  shoulder.animate(80,q=>trs([0,0,.33*Math.sin(tau*2*q)],1,1.16*Math.sin(tau*2*q),across));

  // The chin extends out towards the observer. Keep the lower jaw with
  // the cheek fans, clear of the mane when the guardian bows.
  const hinge=[758,458,-6.4];
  const head=bone('head','shoulders',hinge);
  const lean=q=>beat(q,.247,.086)+beat(q,.748,.09);
  head.animate(128,q=>trs([-.36*lean(q),0,.19*Math.sin(tau*3*q)],
    1,-4.5*lean(q)+2.1*Math.sin(q*tau),across));
  const {paint:eye,close}=eyes(scene,rig,head,hinge,[
    [661,476,21,17,-.56,rig.swatch(628,478,6,10)],[600,475,6,18,1.43,rig.swatch(647,427,7,8)],
  ],[2450,6220]);
  coat('head',[565,411,594,405,620,390,639,362,684,340,728,377,756,382,783,373,760,407,
    826,391,785,433,830,431,793,452,761,465,789,491,753,481,769,512,
    730,499,710,513,678,524,623,577,567,558,591,487,565,473],
    [[585,535,-16.1],[648,489,-8.7],[651,411,-6.3],[741,446,-7.9],[595,476,-6.2]],9.1,{step:1,eye});
  close();
  rig.socket('nose','head',[594,538,-17.8]);

  const near=bone('ear','head',[711,382,-8.4]);
  coat('ear',[651,382,672,346,694,321,723,292,748,273,761,273,775,319,779,366,758,404,
    721,427,693,408],[[751,279,-7.3],[708,374,-8.4]],3.2,{step:1});
  const far=bone('far_ear','head',[639,379,1]);
  coat('far_ear',[591,414,600,361,600,330,608,299,622,271,633,271,657,309,676,345,
    694,391,642,431],[[622,274,.4],[636,374,.1]],2.94,{step:1});
  blend(scene,near,[711,382,-8.4],[710,399,-8.4],[738,330,-8.4]);
  blend(scene,far,[639,379,1],[639,390,1],[626,325,1]);
  const twitch=q=>beat(q,.49,.021)-.64*beat(q,.521,.018);
  near.animate(144,q=>trs(undefined,1,8*twitch(q)+1.64*Math.sin(q*tau*3),across));
  far.animate(144,q=>trs(undefined,1,-6*twitch(q+.043)-1.8*Math.sin(q*tau*2),across));

  const bell=bone('bell','shoulders',[781,550,-11.6]);
  coat('bell',[744,558,768,558,769,542,790,541,792,556,813,573,800,609,766,619,744,595],
    -11.6,2.88,{step:1});
  bell.animate(112,q=>trs(undefined,1,4.6*Math.sin(tau*4*q)+5.4*lean(q-.035),across));
  coat('shoulders',[660,584,678,483,748,425,774,377,814,350,846,320,848,337,887,332,932,312,925,349,952,372,
    930,379,980,414,968,498,993,532,958,534,979,572,942,560,978,601,932,585,
    908,636,881,620,828,665,799,639,780,661,753,645,692,624,686,582],
    [[687,528,-4.2],[761,555,-5],[722,418,-3.4],[910,445,-1.7],[871,563,-3]],9.6);

  // Weight-bearing limbs keep the original foot contacts, independent of
  // chest breathing. Both pairs have their own depth along the stone bank.
  const nearLeg=bone('foreleg','root',[628,733,-7.7]);
  blend(scene,nearLeg,[628,733,-7.7],[633,736,-8],[738,619,-4]);
  nearLeg.animate(80,q=>trs([-.27*lean(q),0,.53*Math.sin(tau*2*q)],1));
  coat('foreleg',[557,771,565,750,613,727,677,639,725,585,800,611,791,652,
    723,703,659,758,630,776,593,777,566,774],
    [[578,758,-8],[662,708,-7.5],[751,625,-3.7]],4.1);
  const rearLeg=bone('far_foreleg','root',[846,732,4]);
  blend(scene,rearLeg,[846,732,4],[844,728,4],[905,600,1]);
  rearLeg.animate(80,q=>trs([-.24*lean(q),0,.49*Math.sin(tau*2*q)],1));
  coat('far_foreleg',[790,757,795,731,821,710,848,662,866,569,957,558,929,649,899,692,875,753,854,763,812,761],
    [[832,745,4],[871,675,3.6],[910,598,1.1]],4.6);
  coat('root',[903,378,947,368,962,330,1058,278,1073,304,1132,300,1098,330,1161,344,1207,378,
    1228,427,1217,497,1237,525,1266,548,1290,601,1332,660,1317,690,1332,744,1320,759,1269,761,
    1246,754,1248,724,1269,699,1242,637,1197,576,1147,539,1117,508,1092,457,1049,451,991,536,937,566,901,484],
    [[937,407,0],[1004,425,2],[1125,431,-.8],[1161,390,.3],[1229,569,-3.9],
     [1288,661,-5],[1291,746,-5]],9.65);
  coat('root',[978,707,1004,690,1048,615,1008,565,992,505,1042,429,1126,430,1089,552,1124,607,
    1089,654,1058,719,1044,736,974,737],
    [[1011,728,8],[1070,606,7],[1066,464,6.2]],6.1);

  plumes(scene,rig);
  flame(rig,true);
  breathe(scene,true);
  return scene.source;
}
