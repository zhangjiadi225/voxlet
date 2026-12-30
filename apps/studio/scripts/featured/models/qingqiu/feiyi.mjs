import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

export function cub(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[358,808,0]);
  const neckAt=[423,719,-1.7];
  const neck=bone('neck','root',neckAt);
  const headAt=[393,614,-2.7];
  const head=bone('head','neck',headAt);
  bone('spark','head',[417,516,-9.6]);
  const listen=q=>beat(q,.228,.068)+.94*beat(q,.67,.082);
  blend(scene,neck,neckAt,neckAt,[398,640,-2]);
  neck.animate(108,q=>trs([.46*listen(q),0,.55*listen(q)+.18*Math.sin(tau*q*3)],1,
    2.59*listen(q)+1.56*Math.sin(tau*q),across));
  head.animate(128,q=>trs(undefined,1,3.2*Math.sin(tau*q*2)-6.24*listen(q)+2.63*beat(q,.442,.036),across));
  const eye=gaze(rig,head,headAt,[
    [383,570,28,26,.02,'fa7350'],[461,553,12,23,.77,'e35444'],
  ],[1.17,3.24,3.55,6.21]);

  // One gill twitches, then its mate, when the hatchling lifts its pearl.
  const near=bone('ear','head',[317,566,-5.5]);
  coat('ear',[223,488,290,503,327,539,335,568,323,606,297,640,235,615],
    [[318,560,-5.5],[246,529,-7.9],[279,606,-7.3]],1.98,{step:1});
  const flick=q=>beat(q,.378,.026)-.43*beat(q,.413,.021)+.71*beat(q,.794,.033);
  near.animate(144,q=>trs(undefined,1,2.7*Math.sin(3*tau*q)+10.5*flick(q),across));
  coat('head',[267,559,310,494,389,467,435,490,467,518,499,587,478,635,378,646,
    313,636,291,595],
    [[318,543,-1.5],[394,568,-3.1],[435,594,-5.9],[412,509,-2.5],[469,557,.6]],6.92,{step:1,eye});
  const far=bone('far_ear','head',[451,521,1.3]);
  coat('far_ear',[417,497,458,443,501,493,497,567,452,582],1.3,1.86,{step:1});
  far.animate(144,q=>trs(undefined,1,-2.1*Math.sin(3*tau*q)-8.4*flick(q-.043),across));

  coat('neck',[329,602,438,598,450,654,472,682,483,736,460,780,375,784,350,725,368,690],
    [neckAt,[392,628,-1.9],[430,749,-3.5]],4.95,{step:1});
  coat('root',[219,750,248,676,334,653,377,686,399,715,468,669,534,700,513,819,265,822],
    [[259,724,0],[307,768,-2.5],[337,693,3],[427,773,-.9],[493,759,2.3]],4.14,{step:1});

  for (const near of [true,false]) {
    const base=near?[246,771,1.6]:[239,741,4.2];
    const tip=near?[136,695,.7]:[194,655,3.7];
    const tail=bone(near?'tail':'far_tail','root',base);
    blend(scene,tail,base,base,tip);
    coat(tail.key,near?[116,682,148,681,190,741,271,741,283,809,148,798]:
      [163,644,207,641,222,693,272,716,263,774,190,751],[base,tip],1.91,{step:1});
    const flame=bone(tail.key+'_torch',tail.key,tip);
    coat(flame.key,near?[71,643,129,580,166,643,166,703,117,717,74,690]:
      [151,552,217,557,242,602,243,664,185,674,160,637],tip[2],1.95,{step:1});
    tail.animate(120,q=>trs(undefined,1,4.1*Math.sin(tau*3*q-(near?.7:0))
      +(near?-6:6)*listen(q-.049),across));
    flame.animate(144,q=>{
      const a=tau*q*5-(near?1.76:0);
      return trs(undefined,[1-.036*Math.sin(a),1,1+.06*Math.sin(a)],4.39*Math.sin(a),across);
    });
  }
  return scene.source;
}

// Keep the heavy fork at rest behind the coil. The lifting wave reaches
// the high tail first. The second catches up just as the first tip flares.
function torches(scene,{bone,coat}) {
  for (const high of [false,true]) {
    const socket=high?[1393,566,6.4]:[1510,545,2.9];
    const bend=high?[1292,333,5.2]:[1451,394,1.1];
    const tip=high?[1327,218,4.8]:[1488,326,1.4];
    const end=high?[1551,79,5.5]:[1680,265,2.8];
    const base=bone(high?'tower':'arc','root',socket);
    const t=high?.061:.233;
    const tucked=high?[.91,1,.62]:[.98,1,.88];
    base.drive('unfurl',[
      [0,trs(undefined,tucked,high?-4:2,across)],[t,trs(undefined,tucked,high?-4:2,across)],
      [t+.27,trs(undefined,[1,1,1.036],high?-1:1,across)],[t+.44,trs(undefined,1,high?1.7:-1.7,across)],
      [t+.625,trs()],[1,trs()],
    ]);
    const curve=bone(base.key+'_bend',base.key,bend);
    blend(scene,curve,bend,socket,tip);
    const edge=high?[1338,621,1345,587,1345,519,1308,466,1250,389,1239,282,1279,213,
      1331,200,1372,254,1321,286,1328,354,1449,450,1468,570,1452,653]:
      [1411,632,1448,581,1462,561,1441,481,1413,387,1429,310,1488,287,1524,357,
        1489,391,1512,439,1598,480,1611,606,1530,605,1462,607];
    coat(curve.key,edge,[socket,bend,tip],high?4.16:4.85);
    const roll=high?.23:1.52;
    curve.animate(144,q=>trs([0,.68*Math.sin(2*tau*q-roll),0],1,
      3.48*Math.sin(2*tau*q-roll)+.92*Math.sin(3*tau*q),across));

    const wick=bone(base.key+'_wick',curve.key,tip);
    wick.drive('unfurl',[
      [0,trs(undefined,.2)],[t+.109,trs(undefined,.27)],[t+.338,trs(undefined,1.095,-2.5,across)],
      [t+.554,trs(undefined,.984,1,across)],[1,trs()],
    ]);
    const flame=bone(base.key+'_flame',wick.key,tip);
    blend(scene,flame,tip,tip,end);
    coat(flame.key,high?[1262,257,1280,146,1404,74,1472,83,1517,18,1591,23,1598,159,
      1556,229,1459,277,1369,268,1318,277]:
      [1429,344,1428,264,1561,215,1622,234,1665,184,1724,209,1715,335,1616,401,
        1531,379,1474,365],[tip,end],2.84);
    flame.animate(144,q=>{
      const a=2*tau*q-roll-1.17;
      return trs([0,.35*Math.sin(a),0],[1+.03*Math.sin(a*2),1,1+.055*Math.sin(a*3)],
        4.8*Math.sin(a)+1.47*Math.sin(3*a),across);
    });
  }
  scene.source.params.unfurl.default_value=1;
}

export function guardian(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[1003,811,0]);
  const neckAt=[812,625,-2];
  const neck=bone('neck','root',neckAt);
  blend(scene,neck,neckAt,[815,624,-2],[988,285,-.1]);
  const bow=q=>beat(q,.267,.079)+.85*beat(q,.717,.074);
  neck.animate(128,q=>trs([-.64*bow(q),.42*Math.sin(2*tau*q),.4*Math.sin(tau*2*q)-.42*bow(q)],
    1,1.45*Math.sin(tau*q)-2.2*bow(q),across));

  const headAt=[842,255,-3.9];
  const head=bone('head','neck',headAt);
  head.animate(128,q=>trs([-.35*bow(q),0,.18*Math.sin(3*tau*q)],1,
    -3.37*bow(q-.032)+1.16*Math.sin(tau*2*q-.62),across));
  bone('spark','head',[692,276,-12.6]);
  const eye=gaze(rig,head,headAt,[[755,346,28,20,-.75,'f19070']],[2.6,5.99]);
  const earAt=[852,256,-6];
  const ear=bone('ear','head',earAt);
  blend(scene,ear,earAt,earAt,[1062,171,-8.7]);
  coat('ear',[808,210,835,152,871,127,932,87,976,85,937,63,952,21,1018,22,
    1047,82,1106,104,1090,143,1156,169,1142,220,1110,207,1093,216,1119,273,
    1079,257,1054,282,1055,330,1014,298,925,282,858,303,833,254],
    [earAt,[1004,76,-7.1],[1103,174,-8.3],[1036,280,-7.4]],3.72);
  ear.animate(128,q=>trs([0,.52*Math.sin(2*tau*q),0],1,
    -2.67*bow(q-.049)+1.64*Math.sin(3*tau*q),across));
  coat('head',[641,292,659,251,725,151,839,89,957,74,931,148,864,239,871,329,
    835,381,745,457,648,463,667,393,638,339],
    [[683,418,-10.8],[754,332,-6.6],[685,262,-5.8],[834,251,-4.1],[844,135,-1.9]],
    8.1,{step:1,eye});
  const far=bone('far_ear','head',[675,254,2.7]);
  coat('far_ear',[571,240,591,153,632,105,653,61,708,59,680,106,
    717,175,711,280,636,334,596,299],2.7,3.2);
  far.animate(124,q=>trs(undefined,1,3.53*bow(q-.026)-1.44*Math.sin(3*tau*q),across));

  // The pale throat spirals in front. Keep the heavy coils planted on the
  // ground as the top of the S leans towards the curious hatchling.
  coat('neck',[693,662,709,519,852,450,923,420,914,355,796,337,787,181,
    918,75,1073,166,1094,197,1122,207,1182,258,1175,417,1106,505,910,616,922,671,788,779,687,709],
    [neckAt,[803,567,-3.6],[1006,450,-1.5],[1095,306,.8],[1008,185,.2],[846,227,-1.3]],9.47);
  coat('root',[673,609,747,547,892,557,931,625,988,645,1104,612,1181,555,1215,485,
    1322,488,1382,574,1375,688,1284,765,1150,835,783,813,696,744],
    [[750,678,-3.6],[832,739,-3.4],[992,720,-4],[1223,596,-1],[1260,718,-1.3]],8.52);
  coat('root',[540,620,703,519,806,512,873,648,924,589,1099,489,1245,476,1382,559,
    1392,611,1447,585,1502,543,1595,515,1608,673,1498,815,650,821,556,748],
    [[577,682,3.1],[740,725,3],[966,598,7],[1169,558,6],[1384,699,2.9]],7.9);
  torches(scene,rig);
  return scene.source;
}
