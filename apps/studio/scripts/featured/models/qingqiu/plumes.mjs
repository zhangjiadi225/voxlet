import { onBank, plumeStart } from '../../../../src/registries/featured/qingqiu.ts';
import { tau,trs } from '../surface.mjs';
import { across } from './acting.mjs';

// Traced plates, in occlusion order. Tips, bends and roots are measured on
// the same drawing. The third coordinate carries the curls forward and back.
const brushes = [
  { id:1, tip:[450,297,6], bend:[813,301,8], root:[1080,377,9],
    edge:[428,315,453,205,587,153,682,169,757,244,816,263,876,229,939,222,984,235,1035,279,
      1106,361,1072,398,976,373,944,289,838,342,776,370,651,301,583,264,514,274,485,302] },
  { id:0, tip:[590,143,10], bend:[832,195,13], root:[1093,367,10],
    edge:[568,152,602,66,736,25,883,60,926,169,921,110,988,113,1018,183,1069,307,
      1132,383,1040,370,938,307,787,292,732,190,703,152,663,136,602,164] },
  { id:2, tip:[463,392,17], bend:[668,340,14], root:[1025,401,10],
    edge:[443,412,460,323,525,284,625,263,761,323,885,359,1036,385,1021,420,796,434,
      678,377,562,364,521,364,466,410] },
  { id:4, tip:[1213,25,4], bend:[1246,216,7], root:[1150,382,5],
    edge:[1196,7,1338,26,1350,132,1312,228,1248,301,1211,386,1145,395,1127,336,1159,243,
      1165,150,1204,87,1230,59] },
  { id:3, tip:[1146,61,15], bend:[1110,201,12], root:[1113,373,10],
    edge:[1014,212,1027,96,1119,33,1177,46,1124,115,1178,209,1209,336,1170,378,
      1084,374,1094,309,1050,272] },
  { id:5, tip:[1399,81,12], bend:[1392,236,11], root:[1180,399,9],
    edge:[1174,395,1185,325,1231,255,1318,193,1382,139,1369,54,1503,82,1504,244,1392,353,
      1269,370,1237,423] },
  { id:6, tip:[1680,383,6], bend:[1459,415,9], root:[1178,397,7],
    edge:[1150,367,1289,366,1377,333,1456,350,1537,258,1673,286,1702,402,1645,364,1606,360,
      1564,363,1546,427,1502,481,1399,500,1246,445,1171,435] },
  { id:8, tip:[1645,674,-4], bend:[1394,636,1], root:[1166,422,4],
    edge:[1148,367,1288,404,1359,428,1408,524,1421,569,1466,602,1557,573,1643,600,1662,694,
      1557,671,1485,721,1404,730,1341,697,1306,659,1290,548,1232,490,1176,467] },
  { id:7, tip:[1700,523,16], bend:[1466,552,13], root:[1179,417,10],
    edge:[1144,390,1397,473,1501,471,1636,417,1711,457,1717,539,1600,529,1494,626,1386,599,
      1296,502,1158,468] },
];

export function plumes(scene,{bone,coat}) {
  for(const {id,root,bend,tip,edge} of brushes) {
    const stalk=bone('fan_'+id,'root',root);
    const wind=bone('wave_'+id,stalk.key,bend);
    bone('tip_'+id,wind.key,tip);
    const delta = p=>onBank(...p).map((n,i)=>n-onBank(...bend)[i]);
    // At the base, the entire brush follows its mount. Distal cells bend
    // into the wind with a smoothly increasing weight towards the tip.
    scene.source.representations.solid.nodes[wind.key].binding={
      kind:'blend',start:delta(root).map(n=>n*.6),end:delta(tip).map(n=>n*.86),
    };
    coat(wind.key,edge,[root,bend,tip],id===2?4.5:7.4);
    wind.animate(128,q=>{
      const a=q*tau-id*.41;
      const sweep=4.8*Math.sin(2*a)+1.27*Math.sin(3*a);
      return trs([0,1.19*Math.sin(a),.27*Math.sin(a*2)],1,sweep,across);
    });
    const start=plumeStart[id];
    const sign=id<4?-1:1;
    stalk.drive('unfurl',[
      [0,trs(undefined,.018,8*sign,across)],[start,trs(undefined,.018,8*sign,across)],
      [start+.102,trs(undefined,.34,5*sign,across)],[start+.238,trs(undefined,1.018,-1.9*sign,across)],
      [start+.323,trs()],[1,trs()],
    ]);
  }
  scene.source.params.unfurl.default_value=1;
}
