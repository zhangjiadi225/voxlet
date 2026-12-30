
import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

export function cub(scene,plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[364,813,0]);
  // The face is part of the same round body. Keep both soles down as the
  // upper half tips, first to listen and then to ring the little bell.
  const hinge=[359,697,-1.5];
  const head=bone('head','root',hinge);
  const bow=bone('knot','head',[339,542,-3.9]);
  const bell=bone('bell','knot',[346,536,-5.8]);
  const left=bone('wing','head',[241,683,-4.2]);
  const right=bone('far_wing','head',[471,679,2.1]);
  bone('spark','bell',[361,557,-7.1]);

  const ring=q=>beat(q,.223,.045)-.63*beat(q,.302,.035)+.83*beat(q,.661,.044)-.57*beat(q,.715,.036);
  blend(scene,head,hinge,[356,790,0],[356,624,-1.5]);
  head.animate(128,q=>trs([.22*ring(q),0,.27*Math.sin(3*q*tau)],[1,1,1+.017*Math.sin(3*q*tau)],
    3.7*ring(q)-1.81*Math.sin(q*tau),across));
  bow.animate(144,q=>trs(undefined,1,-4.51*ring(q-.014)+2.12*Math.sin(q*tau*3),across));
  bell.animate(160,q=>trs(undefined,1,14*ring(q-.043)+6*Math.sin(q*tau*4-.5),across));
  left.animate(144,q=>trs(undefined,1,8.7*Math.sin(q*tau*5)+9.22*ring(q-.017),across));
  right.animate(144,q=>trs(undefined,1,-9.5*Math.sin(q*tau*5-.4)-7.23*ring(q-.018),across));

  const eye=gaze(rig,head,hinge,[
    [345,629,21,21,-.16,'ffe1ae'],[432,621,16,20,.28,'ffdda3'],
  ],[1.36,3.56,3.84,6.68]);
  coat('bell',[329,552,341,534,369,533,388,550,380,580,357,587,335,574],-6,2.1,{step:1});
  coat('knot',[249,487,390,479,411,504,398,552,349,545,316,581,292,582,275,559,249,539],
    [[268,536,-3.3],[345,530,-4.4],[398,522,-3.6]],1.74,{step:1});
  coat('wing',[121,679,169,665,209,644,238,646,264,663,271,703,250,743,209,762,123,729],
    [[238,684,-5.7],[146,704,-6.4]],3.54,{step:1});
  coat('head',[186,664,197,596,277,543,339,520,435,549,467,587,483,655,490,703,478,766,
    418,808,324,813,198,797,201,726],
    [[234,664,-.1],[318,664,-1.6],[402,641,-4.3],[453,669,-2.7],[377,746,-.7],[344,794,-.7]],9.46,
    {step:1,eye});
  coat('far_wing',[457,641,477,634,537,681,535,739,461,742],1.4,2.21,{step:1});
  coat('root',[255,780,465,773,464,830,256,833],[[300,809,-1.8],[427,810,1.4]],1.88,{step:1});
  return scene.source;
}

// Diagonal pairs beat together. The two wings on the far side attach
// behind the round flank, leaving a deep pocket above the lower wing.
const wings=[
  {name:'upper_near',start:.055,side:1,shoulder:[1324,319,-3],tip:[1613,89,-1.4],
    outline:[1265,314,1313,289,1293,235,1307,153,1443,108,1472,2,1637,5,1695,124,
      1692,341,1604,399,1476,434,1397,425,1356,402,1333,369]},
  {name:'lower_near',start:.286,side:1,shoulder:[1285,543,-4.3],tip:[1659,520,-7.2],
    outline:[1218,522,1274,513,1325,456,1374,445,1450,433,1550,463,1598,447,1627,461,
      1675,413,1703,429,1693,584,1601,664,1479,704,1392,689,1337,661,1273,605,1212,587]},
  {name:'upper_far',start:.103,side:-1,shoulder:[738,293,4.7],tip:[506,86,6.81],
    outline:[440,107,506,17,638,3,670,95,713,139,778,162,793,311,743,396,635,414,449,318]},
  {name:'lower_far',start:.335,side:-1,shoulder:[678,514,5.9],tip:[479,481,8.6],
    outline:[442,440,482,398,550,428,654,411,730,421,723,578,675,636,628,655,564,633,
      450,552]},
];

function flight(scene,{bone,coat},wing,index) {
  const {name,start,side,shoulder,tip,outline}=wing;
  const stem=bone(name,'head',shoulder);
  const plume=bone(name+'_fan',stem.key,shoulder);
  blend(scene,plume,shoulder,shoulder,tip);
  coat(plume.key,outline,[shoulder,tip],5.7);
  plume.animate(144,q=>{
    const a=q*tau*3-(index%2)*.92-(index>1?.48:0);
    return trs([0,.87*Math.cos(a),0],1,-side*(5.3*Math.sin(a)+2.4*Math.sin(2*a-.67)),across);
  });
  const turn=(index%2?-19:24)*side;
  stem.drive('unfurl',[[0,trs(undefined,.58,turn,across)],[start,trs(undefined,.58,turn,across)],
    [start+.234,trs(undefined,.82,turn*.58,across)],[start+.472,trs(undefined,1.012,-turn*.075,across)],
    [start+.603,trs()],[1,trs()]]);
}

export function guardian(scene,plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[990,810,0]);
  const hinge=[1034,478,0];
  const head=bone('head','root',hinge);
  const knot=bone('knot','head',[1035,152,-4.7]);
  const bell=bone('bell','knot',[1036,151,-7.8]);
  bone('spark','bell',[1016,204,-12]);

  const nod=q=>beat(q,.262,.065)-.61*beat(q,.365,.05)+.73*beat(q,.682,.06);
  blend(scene,head,hinge,[1033,765,0],[1033,435,0]);
  head.animate(128,q=>trs([-.47*nod(q),0,.48*Math.sin(q*tau*3)],[1,1,1+.013*Math.sin(q*tau*3)],
    -1.1*nod(q)+.49*Math.sin(q*tau),across));
  knot.animate(112,q=>trs(undefined,1,1.46*Math.sin(q*tau*3-.67),across));
  bell.animate(144,q=>trs(undefined,1,4.4*Math.sin(q*tau*3-1.46)+7.8*nod(q-.045),across));

  coat('bell',[951,199,984,159,1017,151,1040,144,1072,181,1075,222,1043,255,1005,259,976,242],
    [[1035,157,-8.2],[1012,211,-10.8]],3.55,{step:1});
  coat('knot',[803,237,947,167,878,164,849,86,936,23,1038,104,1138,29,1232,42,1239,165,
    1123,171,1199,255,1175,282,1118,283,1100,202,1049,162,987,163,924,211,883,277,850,272],
    [[915,132,-4.2],[1042,155,-6.9],[1180,120,-4.4],[854,241,-8],[1145,261,-8.7]],3.37);

  // Three folded forepaws answer the bell one after another. The three
  // weight-bearing paws use the base joint and never move with the wings.
  const paws=[
    [[717,604,-6.8],[651,637,687,621,710,586,743,604,757,649,736,677,678,677]],
    [[951,637,-12],[901,655,917,630,943,625,984,627,1000,650,978,701,932,711,893,703]],
    [[1229,614,-8.4],[1170,651,1196,615,1233,599,1260,617,1269,660,1246,693,1186,682]],
  ];
  paws.forEach(([anchor,outline],i)=>{
    const foot=bone('paw_'+i,'head',anchor);
    coat(foot.key,outline,anchor[2],3.1);
    foot.animate(112,q=>trs([0,0,.24*Math.sin(q*tau*3-i*.52)],1,
      5.6*Math.sin(q*tau*3-i*.52)+7.4*nod(q-i*.036),across));
  });
  wings.slice(0,2).forEach((wing,i)=>flight(scene,rig,wing,i));
  coat('head',[660,527,677,431,713,349,751,287,808,232,906,167,1036,134,1205,158,
    1275,206,1321,253,1403,331,1424,455,1407,595,1316,761,1165,802,1002,778,958,786,
    855,775,767,725,717,704,685,637],
    [[727,438,.4],[853,321,-.7],[955,464,-3.34],[1218,363,-1.63],[1337,499,.82],
      [931,611,-1.3],[1007,715,.16],[1205,691,1]],14.94);
  coat('root',[740,732,796,693,885,737,1020,728,1160,713,1255,717,1267,839,722,839],
    [[796,807,2.8],[992,794,-2.2],[1196,807,.62]],4.33);
  wings.slice(2).forEach((wing,i)=>flight(scene,rig,wing,i+2));
  scene.source.params.unfurl.default_value=1;
  return scene.source;
}
