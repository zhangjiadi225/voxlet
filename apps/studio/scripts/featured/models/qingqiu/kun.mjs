import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

// Keep the socket at the waterline and its required sample inside the
// floating body, invisible even when the flippers fold away.
function waterline(scene,rig,x,y,height) {
  rig.bone('root',undefined,[x,y,0]);
  scene.source.representations.solid.nodes.root.patches.skin.center[2]=height;
}

export function cub(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  waterline(scene,rig,297,785,8);
  const headAt=[343,634,-3];
  const head=bone('head','root',headAt);
  const wave=q=>beat(q,.182,.052)+.77*beat(q,.276,.048)+.9*beat(q,.742,.053);
  head.animate(128,q=>trs([.42*Math.sin(tau*q*2),.58*Math.sin(tau*q),
    .81*Math.sin(tau*q*2)+.42*wave(q)],1,1.65*Math.sin(tau*q*2)-2.9*wave(q),across));

  // A calf waves twice with the raised flipper. The near flipper sculls
  // backwards and its tail kicks a little later to keep the chin afloat.
  const pectoral=bone('fin','head',[257,707,-6.3]);
  coat('fin',[219,706,251,687,273,696,268,728,253,757,225,791,117,797,121,761,174,736],
    [[258,706,-6.3],[191,766,-9.1]],1.8,{step:1});
  pectoral.animate(128,q=>trs(undefined,1,8*Math.sin(4*tau*q)+6*wave(q-.04),across));
  const eye=gaze(rig,head,headAt,[
    [307,629,23,23,-.1,'508eff'],[394,609,13,21,.58,'599bf6'],
  ],[1.1,3.5,3.81,6.45]);
  coat('head',[148,662,179,641,213,535,407,536,427,622,432,662,429,693,
    415,719,367,780,275,781,217,773,181,752,152,727],
    [[171,699,.4],[280,657,-.7],[361,638,-2.3],[419,623,.5],[351,748,.5]],8.1,{step:1,eye});

  const raised=bone('wave','head',[417,677,2.4]);
  coat('wave',[397,655,491,580,507,662,446,719,404,712],[[411,673,2.4],[479,622,1]],1.93,{step:1});
  raised.animate(160,q=>trs(undefined,1,4.3*Math.sin(tau*3*q)-18*wave(q),across));
  bone('spark','wave',[483,618,-.2]);
  const tailAt=[175,691,1];
  const tail=bone('tail','head',tailAt);
  blend(scene,tail,tailAt,[185,708,1],[124,638,2.5]);
  coat('tail',[36,564,186,555,189,611,175,644,203,658,213,748,150,753,39,652],
    [[178,706,1],[122,647,2.5],[170,588,4.6],[64,610,.4]],2.95,{step:1});
  tail.animate(144,q=>trs([0,.44*Math.sin(tau*2*q),0],1,
    7*Math.sin(4*tau*q-.68)+12*wave(q-.069),across));
  return scene.source;
}

export function guardian(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  waterline(scene,rig,865,788,21);
  const glide=bone('glide','root',[944,477,0]);
  const dive=q=>beat(q,.377,.096)+.72*beat(q,.789,.063);
  glide.animate(128,q=>trs([-.54*Math.sin(tau*q),.78*Math.cos(tau*q),.71*Math.sin(2*tau*q-.28)],
    1,.48*Math.sin(tau*q)-.84*dive(q),across));
  const headAt=[732,440,-6];
  const head=bone('head','glide',headAt);
  bone('spark','head',[834,348,-11.2]);

  // The upper coverts lie on top of the long swept-back rays. Keep their
  // leading edge on the shoulder while the gold-tipped feathers separate.
  const hinge=[931,479,-10];
  const wing=bone('pectoral','head',hinge);
  blend(scene,wing,hinge,[975,471,-11],[1390,674,-14]);
  coat('pectoral',[855,441,898,416,957,429,1013,462,1112,501,1193,528,1259,555,
    1248,566,1278,600,1254,606,1280,631,1224,640,1244,659,1180,650,1170,667,
    1125,644,1083,646,1036,676,981,656,949,625,909,556,901,464],
    [hinge,[1066,566,-14],[1240,602,-16]],4.1);
  wing.animate(132,q=>trs([0,-.46*Math.sin(tau*2*q),0],1,
    3.3*Math.sin(tau*2*q-.57)-1.8*dive(q-.046),across));
  const fold=bone('fold','pectoral',[1109,615,-12.8]);
  fold.drive('unfurl',[
    [0,trs(undefined,[.73,.91,.84],7,across)],[.18,trs(undefined,[.8,.96,.86],6,across)],
    [.67,trs(undefined,1.037,-2.7,across)],[.895,trs(undefined,1,.5,across)],[1,trs()],
  ]);
  const fanAt=[1111,613,-12.8];
  const fan=bone('rays','fold',fanAt);
  blend(scene,fan,fanAt,[1100,622,-13],[1500,711,-15.7]);
  coat('rays',[937,535,1095,520,1252,557,1387,596,1493,615,1609,662,1561,750,
    1377,816,1130,790,1009,721,965,658],
    [[958,584,-10],[1107,639,-12],[1291,700,-15],[1548,682,-16]],3.6);
  fan.animate(128,q=>trs([0,.68*Math.sin(2*tau*q),0],1,3.58*Math.sin(2*tau*q-1.45),across));

  const eye=gaze(rig,head,headAt,[[730,451,42,23,-.31,'3055aa']],[2.8,6.45]);
  // A single uninterrupted dome carries the eye and the relief of the brow.
  coat('head',[475,481,519,345,685,252,791,268,868,271,897,363,898,513,
    840,592,648,567,516,551],
    [[520,491,2],[605,478,-4],[728,451,-7],[824,336,-4],[883,495,-4],[696,596,-3]],9.3,{step:1,eye});
  coat('head',[813,258,980,277,1109,333,1199,368,1228,481,1197,579,1072,660,
    947,680,844,663,777,656,631,630,506,557,514,526,836,469],
    [[578,515,-2],[691,547,-4],[873,326,-2],[963,443,-3],[990,572,0],[1167,441,0]],10);
  const far=bone('far_fin','head',[721,619,7]);
  coat('far_fin',[646,573,796,616,805,710,717,764,565,785,568,736,621,638],
    [[708,635,7],[601,757,12]],3.24);
  far.animate(128,q=>trs(undefined,1,6.45*Math.sin(tau*2*q+.87),across));
  const crest=bone('crest','head',[930,291,1.3]);
  coat('crest',[726,289,804,213,1108,188,1190,323,1187,401,1030,353,947,307],
    [[880,279,2.6],[1047,249,.4],[1112,341,2]],3.52);
  crest.animate(96,q=>trs(undefined,[1,1,1+.08*Math.sin(2*tau*q)],1.75*Math.sin(3*tau*q),across));

  // The wave travels from the spine through the narrow peduncle.
  // A delayed opposing roll of the two flukes completes the stroke.
  const keel=[1201,460,2.6];
  const tail=bone('tail','head',keel);
  blend(scene,tail,keel,[1204,437,2.6],[1431,332,4.5]);
  coat('tail',[1109,389,1329,315,1381,305,1415,277,1437,209,1468,151,1498,227,
    1538,243,1501,454,1383,553,1269,614,1162,574],
    [keel,[1333,406,.9],[1457,301,4.5],[1465,201,5.1]],8.4);
  tail.animate(128,q=>trs([0,.9*Math.sin(tau*2*q),0],1,2.3*Math.sin(2*tau*q-1),across));
  const split=[1464,252,5];
  for(const sign of [-1,1]) {
    const span=bone(sign===1?'east':'west','tail',split);
    span.drive('unfurl',[
      [0,trs(undefined,[.56,1,.8],sign*17,across)],
      [sign===1?.14:.24,trs(undefined,[.62,1,.93],sign*13,across)],
      [sign===1?.61:.71,trs(undefined,1.035,sign*-4,across)],[1,trs()],
    ]);
    const fluke=bone(span.key+'_fluke',span.key,split);
    const edge=sign===1 ? [1449,264,1451,136,1513,59,1652,10,1760,9,1758,179,1669,241,1564,227,1520,287] :
      [1117,182,1134,57,1158,9,1238,13,1267,81,1414,70,1481,133,1479,261,1401,281,1359,237,1218,232];
    const tip=sign===1?[1712,39,9]:[1180,58,2];
    blend(scene,fluke,split,split,tip);
    coat(fluke.key,edge,[split,tip,[1465+172*sign,148,4.9+sign*1.75]],3.42);
    fluke.animate(128,q=>trs([0,sign*.87*Math.sin(tau*2*q),0],1,
      2.6*sign*Math.sin(2*tau*q-1.81)+.84*Math.sin(tau*q),across));
  }
  scene.source.params.unfurl.default_value=1;
  return scene.source;
}
