import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

// The dark blue guard hairs and the navy matte share a few shades.
// All real gaps on this plate open to the sky, even inside the curled tail.
function hound(scene,plate) {
  const {width,cutout:navy}=plate;
  const cutout=new Uint8Array(navy.length);
  const queue=new Int32Array(navy.length);
  let end=0;
  function visit(i) {
    if(!navy[i] || cutout[i]) return;
    cutout[i]=1;
    queue[end++]=i;
  }
  visit(0);
  for(let i=0;i<end;i++) {
    const k=queue[i];
    visit(k-1);
    visit(k+1);
    visit(k-width);
    visit(k+width);
  }
  return carving(scene,{...plate,cutout});
}

// A pair of eager yips. The tipped ear flops back a little after the
// nose comes down. Weight stays on the big front toes throughout.
export function cub(scene, plate) {
  const rig=hound(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[335,786,0]);
  const bib=bone('bib','root',[333,732,0]);
  const hinge=[350,627,-3];
  const head=bone('head','bib',hinge);
  const bark=q=>beat(q,.202,.033)+.83*beat(q,.269,.029)+.72*beat(q,.758,.039);
  const listen=q=>beat(q,.482,.072);
  bib.animate(120,q=>trs([.23*bark(q),0,.19*Math.sin(tau*4*q)+.4*bark(q)],1,-1.26*bark(q),across));
  head.animate(160,q=>trs([.12*bark(q),0,.11*Math.sin(tau*3*q)],1,
    2*Math.sin(tau*q)-7.8*bark(q)+6.5*listen(q)+2.6*bark(q+.045),across));
  const eye=gaze(rig,head,hinge,[
    [364,556,27,25,-.12,'353558'],[432,539,12,18,.32,'3e4164'],
  ],[1.58,2.12,4.45,6.94]);
  coat('head',[241,540,281,539,317,494,332,474,380,477,419,486,456,501,478,582,450,617,
    414,642,368,642,300,628,254,621],
    [[300,553,-3.7],[390,541,-4.3],[430,566,-9.2],[442,522,-2.9]],7.1,{step:1,eye});

  const near=bone('pricked_ear','head',[300,515,-4.8]);
  coat(near.key,[240,444,282,422,322,449,353,488,309,545,263,566,234,534],-4.8,2.9,{step:1});
  near.animate(144,q=>trs(undefined,1,-10*listen(q+.031)+5*bark(q-.012),across));
  const fold=bone('folded_ear','head',[389,479,.5]);
  coat(fold.key,[346,483,364,428,420,420,471,461,465,493,421,492,415,516,378,497],.5,2.86,{step:1});
  fold.animate(160,q=>trs(undefined,1,13*bark(q-.026)-8*bark(q-.052)
    -17*listen(q-.02)+2.2*Math.sin(tau*5*q),across));

  const bell=bone('bell','bib',[400,644,-7.3]);
  coat('bell',[386,660,394,652,395,640,411,639,412,651,428,662,427,681,405,691,387,681],
    -7.3,1.68,{step:1});
  bone('spark','bell',[408,669,-9]);
  bell.animate(128,q=>trs(undefined,1,3.1*Math.sin(tau*4*q)+13*bark(q-.028)-8*bark(q-.064),across));
  coat('bib',[264,649,290,608,403,609,447,632,453,691,404,745,379,738,362,703,321,674],
    [[310,645,-2.2],[396,670,-3.2],[394,712,-2.8]],4.9,{step:1});
  coat('root',[308,663,370,667,377,708,380,743,396,784,357,802,331,783,323,746],
    [[342,686,-2.4],[359,779,-4.4]],2.55,{step:1});
  coat('root',[203,715,252,661,308,638,370,665,434,671,444,732,468,777,444,801,228,801,212,759],
    [[262,712,-.9],[297,778,-4],[423,771,3.8]],5.2,{step:1});

  const tail=bone('tail','root',[225,724,3.6]);
  coat('tail',[77,640,132,515,235,510,262,575,249,626,259,687,228,766,172,773,106,746],
    [[226,720,3.6],[140,664,4.2],[194,573,1.8]],3.8,{step:1});
  tail.animate(160,q=>trs(undefined,1,3.6*Math.sin(tau*4*q)
    +8*Math.sin(tau*12*q)*(.78*beat(q,.24,.112)+beat(q,.766,.101)),across));
  return scene.source;
}

// A low warning bow pushes the ruff forward. Each lock of flame lifts
// from its own seam, then the last curl springs above the haunch.
export function guardian(scene, plate) {
  const rig=hound(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[1080,785,0]);
  const shoulders=bone('shoulders','root',[1000,503,0]);
  const hinge=[849,393,-5.8];
  const head=bone('head','shoulders',hinge);
  const brace=q=>beat(q,.25,.067)+.74*beat(q,.674,.063);
  shoulders.animate(96,q=>trs([-.29*brace(q),0,.36*Math.sin(tau*2*q)],1,-1.7*brace(q),across));
  head.animate(128,q=>trs([-.32*brace(q),0,.17*Math.sin(tau*3*q)],1,
    2.6*Math.sin(tau*q)-4.1*brace(q)+3.4*brace(q-.13),across));
  const eye=gaze(rig,head,hinge,[
    [697,391,25,19,-.44,'23203b'],[625,404,6,10,1.25,'292339'],
  ],[3.35,6.92]);

  coat('head',[576,349,613,289,672,237,702,229,789,245,820,263,889,258,886,305,916,309,
    879,317,936,361,899,352,924,404,894,386,881,443,855,422,838,456,824,438,
    809,476,779,464,729,479,679,516,613,513,567,479,612,416],
    [[617,461,-15.8],[682,407,-10],[692,305,-6],[790,371,-7.8],[853,419,-6.1]],9.3,{step:1,eye});
  const ear=bone('near_ear','head',[757,267,-7.4]);
  coat(ear.key,[679,148,719,144,803,192,824,235,819,296,769,319,696,276],-7.4,3.2,{step:1});
  const far=bone('far_ear','head',[640,269,.4]);
  coat(far.key,[572,178,629,180,693,223,682,271,607,323],.4,3.2,{step:1});
  const pin=q=>beat(q,.218,.033)-.6*beat(q,.29,.05)+beat(q,.673,.04);
  ear.animate(144,q=>trs(undefined,1,7*pin(q)-1.2*Math.sin(tau*3*q),across));
  far.animate(144,q=>trs(undefined,1,4.2*pin(q+.023)+1.4*Math.sin(tau*2*q),across));

  const bell=bone('bell','shoulders',[836,503,-11.6]);
  coat('bell',[797,527,821,516,826,491,847,493,852,514,872,526,877,563,855,581,819,581,799,558],
    -11.6,3.35,{step:1});
  bone('spark','bell',[838,548,-14.8]);
  bell.animate(112,q=>trs(undefined,1,3.7*Math.sin(tau*4*q)-8.3*brace(q-.046),across));
  coat('shoulders',[708,537,756,415,838,333,921,304,982,347,1006,348,1014,318,1049,359,
    1059,421,1036,443,1066,472,1024,462,1033,531,997,520,1008,583,989,571,1013,618,
    974,628,969,650,931,639,902,666,847,650,788,602,747,570,720,543],
    [[788,492,-4.8],[856,556,-5.4],[899,458,-3.5],[984,380,-1.8],[968,560,-2.8]],9.1);

  // Fur crests are traced from front to back. The two outward curls
  // straddle the shoulder and slide over the undercoat as it expands.
  const crests=[
    {base:[951,313,-2],tip:[1181,334,-2],edge:[795,249,949,216,1046,229,1098,301,
      1184,335,1152,350,1208,368,1225,425,1182,438,1177,369,1112,377,1071,352,
      1079,399,1037,425,1036,373,990,323,942,356,860,345,797,321]},
    {base:[1132,261,.8],tip:[1300,273,2],edge:[823,266,938,183,1067,182,1146,207,1203,241,
      1264,226,1343,220,1333,288,1271,318,1178,317,1216,277,1115,307,1083,271,1026,235,955,262]},
    {base:[942,218,2.6],tip:[1080,103,3],edge:[721,205,797,90,885,103,940,40,1026,27,
      1024,69,1110,62,1175,117,1147,154,1013,191,953,203,882,259,792,294]},
    {base:[1120,208,5],tip:[1246,99,6],edge:[847,274,967,136,1173,126,1190,59,1269,66,
      1278,202,1253,260,1158,283,1046,349,932,351]},
    {base:[1276,364,2],tip:[1406,294,2],edge:[1032,320,1131,272,1236,252,1358,288,1417,249,
      1435,329,1384,360,1414,394,1369,370,1330,374,1299,359,1313,397,1243,388,1194,338,1140,338]},
  ];
  crests.forEach(({base,tip,edge},i)=>{
    const crest=bone('crest_'+i,i===0?'shoulders':'root',base);
    blend(scene,crest,base,base,tip);
    coat(crest.key,edge,[base,tip],4.4);
    crest.animate(112,q=>trs(undefined,1,2.4*Math.sin(tau*4*q-i*.51)
      +1.09*Math.sin(tau*7*q-i*.39)-3.8*brace(q-i*.015),across));
  });

  // A fixed diagonal from the leading paw to the far hip carries the
  // weight. The four cuffs have separate depths along the bank.
  coat('root',[514,796,529,723,588,712,707,500,772,486,862,593,842,688,727,761,675,799],
    [[600,777,-5.8],[685,670,-3.8],[780,568,-1.7]],5.2);
  coat('root',[932,791,940,728,984,684,996,526,1006,385,1084,319,1193,358,1162,418,1194,408,1180,459,
    1192,487,1154,515,1200,512,1185,559,1143,632,1108,765,1095,801,972,801],
    [[1014,765,-5.5],[1075,644,-5],[1088,489,-2.5],[1081,388,-1]],7.5);
  coat('root',[1016,305,1160,275,1334,296,1397,329,1440,366,1476,439,1500,539,1550,566,
    1608,794,1441,798,1423,687,1286,626,1246,535,1191,567,1110,618,1036,522],
    [[1133,435,1.5],[1227,454,1.1],[1367,471,-1.6],[1455,600,-4],[1518,759,-5.3]],9.5);
  coat('root',[1122,517,1264,474,1322,619,1276,786,1127,774,1110,693],
    [[1227,531,6.7],[1262,648,6.4],[1188,755,7.3]],5.8);

  const base=[1411,383,3.6];
  const plume=bone('flame_root','root',base);
  const tail=bone('tail',plume.key,base);
  const tip=[1497,100,.8];
  blend(scene,tail,base,base,tip);
  coat('tail',[1331,73,1480,17,1641,15,1737,185,1746,400,1594,494,1491,492,
    1381,415,1344,323,1483,302,1454,282,1322,246],
    [base,[1633,317,4.6],tip],7);
  tail.animate(128,q=>trs(undefined,1,5.3*Math.sin(tau*3*q)-4.2*brace(q-.059),across));
  plume.drive('unfurl',[
    [0,trs(undefined,.43,22,across)],[.29,trs(undefined,.43,22,across)],
    [.65,trs(undefined,1.014,-3,across)],[.9,trs()],[1,trs()],
  ]);
  scene.source.params.unfurl.default_value=1;
  return scene.source;
}
