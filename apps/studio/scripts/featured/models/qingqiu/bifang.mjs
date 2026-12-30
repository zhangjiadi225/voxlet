
import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

export function cub(scene,plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[311,819,0]);
  const bib=bone('bib','root',[301,745,0]);
  const hinge=[337,644,-1];
  const head=bone('head','bib',hinge);
  const crest=bone('crest','head',[321,545,-2]);
  const wave=bone('wave','bib',[398,679,2.3]);
  const wing=bone('wing','bib',[314,682,-4.2]);
  const tail=bone('tail','bib',[270,689,3]);
  bone('spark','wave',[449,608,2.1]);

  // The chick tests its balance and makes a second, smaller salute.
  const offer=q=>beat(q,.208,.051)+.73*beat(q,.714,.056);
  bib.animate(112,q=>trs([.09*offer(q),0,.095*Math.sin(q*tau*3)],1,2.3*offer(q)-1.27*Math.sin(q*tau),across));
  head.animate(120,q=>trs([.254*offer(q),0,.155*Math.sin(q*tau*2)],1,-6.3*offer(q)+3.2*beat(q,.45,.057),across));
  crest.animate(128,q=>trs(undefined,1,4.6*Math.sin(q*tau*3)+7*offer(q-.026),across));
  blend(scene,wave,[398,679,2.3],[391,679,2.3],[431,634,2.1]);
  wave.animate(128,q=>trs(undefined,1,6.2*Math.sin(q*tau*3)-17*offer(q),across));
  wing.animate(128,q=>trs(undefined,1,6*offer(q-.013)-4.1*Math.sin(q*tau*3),across));
  tail.animate(120,q=>trs(undefined,1,4.2*Math.sin(q*tau*3-.62),across));

  const eye=gaze(rig,head,hinge,[
    [330,601,24,22,-.06,'74bec7'],[391,585,10,18,.22,'55bbcd'],
  ],[.94,3.26,3.55,6.65]);
  coat('crest',[233,481,305,480,364,514,372,566,360,568,336,546,312,548,284,556,246,552],
    [[359,556,-4],[270,533,-1]],2,{step:1});
  coat('head',[229,578,254,548,294,522,367,518,397,545,429,600,409,638,389,651,
    351,659,309,662,250,650],[[273,584,0],[329,602,-1.5],[390,580,-2.7],[390,611,-7]],7.2,{step:1,eye});
  coat('wing',[206,697,264,664,307,653,327,667,327,690,315,712,297,728,270,739,
    212,736,193,701],[[307,680,-4.3],[220,715,-5.4]],2.5,{step:1});
  coat('bib',[241,690,263,664,326,636,381,642,409,655,413,689,386,748,319,767,256,759,229,722],
    [[293,718,-1],[369,688,-1.8],[316,750,.2]],5.8,{step:1});
  coat('wave',[384,650,413,634,465,585,472,674,410,717,384,689],
    [[395,673,2.3],[448,611,2.1]],2.15,{step:1});
  coat('tail',[173,621,228,627,282,677,266,708,180,707],2.8,2.4,{step:1});
  coat('root',[275,742,322,742,323,794,370,801,371,837,267,838],0,1.18,{step:1});
  return scene.source;
}

export function guardian(scene,plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[900,811,0]);
  const breast=bone('breast','root',[958,514,.3]);
  const neck=bone('neck','breast',[805,387,-1.4]);
  const hinge=[629,278,-4.4];
  const head=bone('head','neck',hinge);
  const plume=bone('crest','head',[544,237,-4]);
  bone('spark','head',[453,523,-8.8]);
  const bow=q=>beat(q,.239,.081)+.81*beat(q,.747,.079);
  breast.animate(112,q=>trs([0,0,.24*Math.sin(q*2*tau)],1,-.86*bow(q),across));
  blend(scene,neck,[805,387,-1.4],[805,357,-1.4],[731,240,-2.8]);
  blend(scene,plume,[544,237,-4],[540,257,-4],[708,162,-2.4]);
  neck.animate(112,q=>trs([-.23*bow(q),0,.18*Math.sin(q*2*tau)],1,-1.91*bow(q),across));
  head.animate(128,q=>trs(undefined,1,1.86*Math.sin(q*tau)-4.6*bow(q)+2*beat(q,.454,.05),across));
  plume.animate(128,q=>trs(undefined,1,2.94*bow(q-.035)+1.8*Math.sin(q*3*tau),across));

  // Follow the lap of red over white before the blue arc of the neck.
  const eye=gaze(rig,head,hinge,[[574,332,19,14,-.73,'ffd694']],[2.35,5.34,7.16]);
  coat('head',[442,535,445,515,514,362,484,312,493,234,516,296,551,262,580,201,594,226,625,161,
    653,188,651,237,690,197,671,273,691,267,670,316,569,382,461,535],
    [[455,521,-8.8],[538,366,-7.6],[577,304,-4.8],[623,258,-4]],5.38,{step:1,eye});
  coat('crest',[488,241,538,115,692,74,749,24,789,25,796,105,885,71,925,161,922,247,
    887,234,811,173,743,164,670,174,602,235,531,349],
    [[529,312,-5],[580,174,-4],[767,112,-1],[898,188,1]],2.73);
  coat('neck',[598,223,683,167,776,168,882,219,898,291,861,376,830,411,843,436,812,443,
    773,407,792,370,737,355,675,338,734,304,664,288,637,290],
    [[628,256,-3.7],[740,199,-2.3],[824,264,-1.68],[816,377,-4.1]],4.2);
  coat('breast',[617,472,646,383,717,337,781,321,848,352,914,308,869,380,927,358,905,398,
    926,402,895,425,993,453,941,469,963,492,901,484,839,507,909,559,867,565,823,549,
    860,587,802,561,823,623,747,616,654,555],[[724,434,-4.5],[814,414,-3.5],[910,451,-5.2],[781,535,-3.7]],6);

  // One planted foot. The upper wing opens from the carpal fold, then
  // the secondary feathers follow from their own, lower attachment.
  const wing=bone('wing','breast',[923,382,-1.7]);
  const bank=bone('bank','wing',[1056,250,-2]);
  const fan=bone('fan','bank',[1083,235,-1.8]);
  const lower=bone('lower','bank',[1063,285,-1.5]);
  blend(scene,wing,[923,382,-1.7],[923,382,-1.7],[1070,228,-2]);
  wing.animate(96,q=>trs([0,.36*Math.sin(q*tau),0],1,.97*Math.sin(q*tau*2),across));
  bank.animate(112,q=>trs(undefined,1,.68*Math.sin(q*tau*2-.65),across));
  coat('wing',[831,373,913,289,964,245,978,290,1009,273,991,234,928,204,935,128,995,91,
    1028,86,1093,63,1080,114,1120,131,1099,184,1146,180,1116,223,1142,210,1108,265,
    1131,251,1108,297,1139,296,1089,328,1120,342,1091,362,1178,427,1212,543,
    1168,490,1151,594,1091,454,998,427,942,458,851,419],
    [[873,367,-3.2],[994,342,-4.5],[1054,181,-2],[1114,412,-5],[1154,541,-5]],4.66);
  coat('fan',[1011,260,1031,126,1119,27,1270,6,1350,13,1358,46,1442,52,1572,2,1585,50,
    1517,125,1631,101,1687,66,1694,203,1618,230,1492,226,1372,203,1279,191,1182,216,
    1090,286],[[1061,214,-1.6],[1252,110,1.2],[1534,86,4.1],[1648,130,6.4]],4.86);
  coat('lower',[1034,243,1132,171,1282,164,1351,180,1475,215,1577,233,1646,229,1627,330,
    1503,329,1507,386,1413,385,1392,418,1336,411,1336,449,1250,430,1114,384,1027,336],
    [[1071,264,-1.6],[1219,279,1.4],[1519,281,4.4],[1324,411,1.4]],4.4);

  const tail=bone('tail','breast',[1081,447,1]);
  const stream=bone('stream','tail',[1210,538,3]);
  blend(scene,stream,[1210,538,3],[1130,502,2],[1440,667,1]);
  tail.animate(120,q=>trs([0,.65*Math.sin(q*tau),0],1,1.74*Math.sin(q*tau*2-.82),across));
  stream.animate(120,q=>trs(undefined,1,1.86*Math.sin(q*tau*2-1.67),across));
  coat('breast',[852,347,962,323,1091,328,1163,388,1190,473,1170,560,1139,670,1056,607,
    1056,535,1003,507,1017,542,915,506,865,528,816,473],
    [[881,435,0],[1022,405,.7],[1092,481,-.1]],8.16);
  coat('stream',[1057,380,1135,352,1247,437,1348,463,1460,447,1553,507,1550,565,1649,600,
    1673,679,1627,757,1574,794,1424,842,1279,810,1189,763,1181,726,1314,708,
    1272,695,1154,684,1094,602],[[1107,418,1.6],[1291,554,4.4],[1499,690,2.4],[1273,768,-1.8]],6.3);
  coat('root',[761,781,886,744,910,566,917,487,1007,497,1011,550,961,601,985,643,944,676,
    934,751,1013,786,1008,851,763,849],[[910,783,0],[931,619,.2],[967,512,1.2]],2.31,{step:1});
  fan.drive('unfurl',[[0,trs(undefined,.6,13,across)],[.35,trs(undefined,.72,8,across)],
    [.79,trs(undefined,1.009,-.58,across)],[1,trs()]]);
  lower.drive('unfurl',[[0,trs(undefined,.64,-9,across)],[.42,trs(undefined,.72,-5,across)],
    [.89,trs(undefined,1.011,.66,across)],[1,trs()]]);
  scene.source.params.unfurl.default_value=1;
  return scene.source;
}
