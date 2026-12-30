import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

export function cub(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[296,778,-4.4]);
  const chestAt=[344,691,0];
  const chest=bone('chest','root',chestAt);
  blend(scene,chest,chestAt,[348,698,0],[365,627,-1]);
  const headAt=[370,573,-1.5];
  const head=bone('head','chest',headAt);
  const hello=q=>beat(q,.202,.047)+.67*beat(q,.311,.038)+.92*beat(q,.743,.062);
  chest.animate(112,q=>trs([.39*hello(q),0,.18*Math.sin(3*tau*q)],1,1.1*hello(q),across));
  head.animate(128,q=>trs([.22*hello(q),0,.08*Math.sin(2*tau*q)],1,
    2.45*Math.sin(tau*q)-6.5*hello(q+.016),across));
  const eye=gaze(rig,head,headAt,[
    [363,535,22,19,.12,'69bd80'],[425,526,9,17,.4,'77c89c'],
  ],[.93,3.26,4.45,6.49]);
  const beard=bone('whisker','head',[442,557,-4.1]);
  coat('whisker',[439,553,454,550,452,522,491,522,490,580,445,573],-4.1,.63,{step:1});
  beard.animate(128,q=>trs(undefined,1,9*Math.sin(tau*5*q)-11*hello(q-.043),across));
  coat('head',[221,466,237,389,342,390,334,392,410,385,447,536,444,567,419,590,
    384,599,292,614,235,553],
    [[256,508,.1],[303,549,-2],[368,528,-2.2],[418,557,-6],[411,480,.4]],5.6,{step:1,eye});

  const paw=bone('paw','chest',[413,646,1.1]);
  coat('paw',[393,632,421,611,432,580,481,580,487,630,439,678,400,670],
    [[410,651,1.1],[455,614,-3.8]],2.1,{step:1});
  bone('spark','paw',[456,612,-5.7]);
  paw.animate(144,q=>trs([.15*hello(q),0,.14*hello(q)],1,
    -19*hello(q)+6*hello(q+.068)+2.35*Math.sin(tau*q*3),across));
  const arm=bone('arm','chest',[334,642,-6]);
  coat('arm',[312,660,329,627,347,629,364,648,388,658,388,685,369,694,344,686,318,682],
    [[332,644,-6],[371,670,-7.4]],2.28,{step:1});
  arm.animate(96,q=>trs(undefined,1,3.8*hello(q-.03)+1.4*Math.sin(3*tau*q),across));
  coat('chest',[299,670,303,615,333,564,395,571,413,618,411,639,418,672,413,698,386,726,
    361,736,338,709,307,692],[[326,642,-1],[367,618,0],[395,665,-2.2],[336,703,-.5]],5.76,{step:1});
  coat('root',[254,677,313,649,369,671,432,698,432,785,264,788,258,740],
    [[286,710,-5.1],[294,765,-4.4],[337,722,0],[392,737,3.2]],4.68,{step:1});

  // A short burst of wingbeats follows each attempt at waving.
  const wing=bone('wing','chest',[305,645,1.1]);
  coat('wing',[119,623,193,554,267,568,303,615,327,625,315,649,284,681,194,664,124,648],
    [[308,644,1.1],[246,583,-3],[138,631,-1.4]],2.34,{step:1});
  wing.animate(160,q=>trs([0,.41*Math.sin(tau*4*q),0],1,
    (3.45+7.25*hello(q-.046))*Math.sin(8*tau*q)-6.5*hello(q),across));
  const hip=[257,730,2];
  const brush=bone('brush','root',hip);
  blend(scene,brush,hip,[263,729,2],[144,717,2.6]);
  coat('brush',[68,636,177,639,191,711,251,673,294,659,298,746,250,779,75,758],
    [hip,[184,748,2.8],[117,691,1.8]],3.46,{step:1});
  brush.animate(112,q=>trs(undefined,1,3.8*Math.sin(tau*3*q-.4)+5.65*hello(q-.041),across));
  return scene.source;
}

// The two wing wrists lift in sequence. Separate shoulder controls keep
// the gold shoulder guards seated when the outer membranes open.
function wings(scene,{bone,coat}) {
  for (const near of [true,false]) {
    const socket=near?[958,481,-3.2]:[1001,443,6.5];
    const elbow=near?[1130,224,-3.8]:[995,198,7];
    const tip=near?[1703,105,.5]:[1331,34,11];
    const base=bone(near?'near_wing':'far_wing','root',socket);
    const wait=near?.045:.175;
    const tucked=near?[.65,1,.61]:[.58,1,.58];
    base.drive('unfurl',[
      [0,trs(undefined,tucked,near?4:13,across)],[wait,trs(undefined,tucked,near?5:14,across)],
      [wait+.24,trs(undefined,[.84,1,.84],near?2:7,across)],[wait+.477,trs(undefined,1.021,-1.45,across)],
      [wait+.675,trs(undefined,1,.42,across)],[1,trs()],
    ]);
    const fan=bone(base.key+'_fan',base.key,elbow);
    blend(scene,fan,elbow,socket,near?[1443,142,-1]:[1232,68,10]);
    const edge=near?[920,536,932,451,960,416,1041,372,1091,325,1107,298,1113,253,1093,234,
      1113,179,1174,127,1267,93,1403,23,1663,32,1735,72,1724,144,1598,163,1601,286,
      1471,319,1460,376,1401,359,1312,367,1303,418,1242,389,1186,432,1177,404,
      1142,401,1103,420,1029,476,971,516]:
      [945,445,966,367,980,319,980,220,936,220,939,148,1043,61,1218,8,1373,8,1374,62,
       1256,86,1247,176,1183,255,1129,378,1037,490];
    coat(fan.key,edge,[socket,elbow,tip,near?[1291,310,-1.4]:[1114,223,9]],near?4.12:3.41);
    fan.animate(128,q=>{
      const a=tau*2*q-(near?.53:0);
      const flex=beat(q,near?.35:.29,.069)+.72*beat(q,near?.791:.748,.061);
      return trs([0,.78*Math.sin(a),.21*Math.sin(a)],[1,1,1+.014*Math.sin(a-.74)],
        (near?1.12:1.43)*Math.sin(a)-1.45*flex,across);
    });
  }
  scene.source.params.unfurl.default_value=1;
}

export function guardian(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[811,777,-7]);
  const neckAt=[809,563,-.6];
  const neck=bone('neck','root',neckAt);
  const bow=q=>beat(q,.242,.079)+.82*beat(q,.75,.076);
  blend(scene,neck,neckAt,neckAt,[814,383,-2]);
  neck.animate(112,q=>trs([-.33*bow(q),0,.24*Math.sin(tau*2*q)],1,
    -1.74*bow(q)+.83*Math.sin(tau*2*q),across));
  const headAt=[785,359,-4.8];
  const head=bone('head','neck',headAt);
  head.animate(128,q=>trs([-.16*bow(q),0,.18*Math.sin(tau*2*q)],1,
    -3.21*bow(q)+1.28*Math.sin(tau*q),across));
  bone('spark','head',[552,398,-10.6]);
  const eye=gaze(rig,head,headAt,[[593,437,22,14,-.62,'407a55']],[2.12,6.33]);

  // The two ivory whiskers cross the neck in front of the throat plates.
  const muzzle=[620,464,-11];
  const whiskers=bone('whiskers','head',muzzle);
  blend(scene,whiskers,muzzle,[651,451,-11],[820,380,-10]);
  coat('whiskers',[624,445,650,417,694,417,753,419,787,383,811,349,849,345,872,359,
    858,375,824,361,804,374,794,438,783,469,706,479,685,464,633,462],
    [muzzle,[750,431,-12],[837,352,-9]],.96,{step:1});
  whiskers.animate(128,q=>trs([0,.4*Math.sin(2*tau*q),0],1,
    3.22*Math.sin(tau*3*q)-2.95*bow(q-.044),across));
  coat('head',[488,526,517,470,495,327,511,207,637,104,714,99,737,135,787,139,797,83,
    883,88,884,154,772,216,771,244,810,275,765,332,784,363,749,418,704,440,
    694,499,638,499,593,522,581,555,516,555],
    [[515,511,-12.3],[583,433,-8.1],[555,297,-1],[623,319,-5],[729,278,-4],
      [752,350,-3.6],[837,142,-2.6],[666,157,2.5]],6.6,{step:1,eye});

  const crestAt=[750,278,-3];
  const crest=bone('mane','head',crestAt);
  blend(scene,crest,crestAt,[778,282,-3],[966,308,-1.9]);
  coat('mane',[669,313,726,224,931,151,979,265,1025,245,1029,306,990,350,
    1043,329,1024,394,939,445,898,417,869,373,814,348,734,381],
    [crestAt,[888,248,-1],[925,377,-1.5],[1013,349,2.5]],5.26);
  crest.animate(112,q=>trs([0,.51*Math.sin(tau*3*q),0],1,2.78*Math.sin(tau*2*q-.62),across));

  // The near foreleg and hind haunch sit forward of the chest. All four
  // claw contacts stay planted while the neck and wing fan move.
  coat('root',[817,598,828,540,857,508,882,504,921,496,949,502,960,488,981,490,
    978,534,930,556,949,598,991,567,1014,600,1010,672,950,686,895,732,891,788,
    742,790,743,716,814,706,881,642,859,634],
    [[875,556,-6.3],[934,618,-7],[857,709,-8],[821,751,-7]],4.79);
  coat('root',[1153,463,1205,441,1258,455,1334,502,1348,594,1388,615,1427,670,1459,741,
    1453,791,1307,786,1298,710,1361,707,1355,674,1239,645,1191,548],
    [[1215,498,-2.4],[1266,568,-4],[1339,642,-6.2],[1398,745,-6]],5.78);
  coat('neck',[698,575,733,468,759,428,743,342,828,317,922,374,949,465,913,525,880,636,
    871,671,764,651,706,624],
    [[754,567,-2],[801,466,-1.2],[813,354,-2.3],[875,432,-.4],[859,564,.7]],7.85);
  wings(scene,rig);
  coat('root',[777,549,854,510,1029,425,1136,385,1248,389,1366,418,1429,551,
    1399,621,1328,604,1225,577,1140,532,1086,586,991,675,868,694,758,666],
    [[801,572,.4],[1003,534,-.2],[1147,486,0],[1269,515,0],[1367,560,1.6]],9.36);
  coat('root',[478,735,587,684,622,633,680,598,619,607,635,479,740,492,786,603,
    733,686,651,707,617,782,495,785],
    [[702,573,4.6],[679,663,5.3],[553,750,5.8]],4.12);
  coat('root',[1011,778,1014,717,1103,693,1119,671,1050,652,1063,541,1167,519,
    1214,580,1159,606,1210,643,1149,728,1158,777],
    [[1128,585,6],[1160,657,6.4],[1096,744,6.8]],5.36);

  const base=[1415,644,3];
  const tail=bone('tail','root',base);
  blend(scene,tail,base,[1410,635,3],[1611,497,4.4]);
  coat('tail',[1295,478,1379,476,1453,470,1567,552,1590,527,1558,490,1625,438,1686,507,
    1671,624,1551,713,1396,697,1338,625],
    [base,[1540,636,3.6],[1646,537,4.4],[1635,467,4.8]],4.5);
  tail.animate(112,q=>trs([0,.92*Math.sin(2*tau*q),0],1,2.63*Math.sin(tau*2*q+.69),across));
  const tuftAt=[1631,504,4.4];
  const tuft=bone('tuft','tail',tuftAt);
  blend(scene,tuft,tuftAt,tuftAt,[1593,361,5.5]);
  coat('tuft',[1427,456,1454,314,1715,271,1755,363,1744,463,1662,482,1659,524,
    1608,544,1572,516,1516,514],[tuftAt,[1528,401,3.3],[1701,341,6.2]],5.54);
  tuft.animate(112,q=>trs(undefined,1,4.2*Math.sin(tau*2*q-.34),across));
  return scene.source;
}
