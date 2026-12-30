import { tau, trs } from '../surface.mjs';
import { carving } from './carve.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

// Look up first. Draw the elbow in and make two quick batting strokes.
// The spark follows the pad, including the little curl of the wrist.
export function cub(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[344,794,0]);
  const chest=bone('chest','root',[353,720,-.4]);
  const hinge=[383,631,-3.6];
  const head=bone('head','chest',hinge);
  const bat=q=>beat(q,.247,.033)+.71*beat(q,.335,.028)+.8*beat(q,.724,.036);
  const watch=q=>beat(q,.19,.059)+beat(q,.663,.059);
  chest.animate(128,q=>trs([.38*bat(q),0,.14*Math.sin(tau*3*q)+.24*watch(q)],1,
    -1.4*watch(q)+1.9*bat(q),across));
  head.animate(128,q=>trs([.31*bat(q),0,.14*Math.sin(tau*3*q)],1,
    -5.6*watch(q)+4*bat(q-.021)+2.8*Math.sin(tau*q),across));
  const eye=gaze(rig,head,hinge,[
    [382,575,27,21,-.11,'ffcf99'],[448,559,13,19,.32,'ffe1ac'],
  ],[.76,3.16,3.42,6.65]);
  coat('head',[292,585,305,565,320,528,336,500,384,490,427,502,462,525,485,563,535,552,
    534,606,484,607,469,629,428,647,395,654,345,645,300,633,289,606,289,593],
    [[315,561,-3.8],[391,532,-3.9],[443,585,-9.1],[450,540,-3.3]],7.15,{step:1,eye});
  const ear=bone('ear','head',[320,543,-4.6]);
  coat('ear',[272,469,304,467,360,508,341,554,293,582,285,551,276,524],-4.6,2.7,{step:1});
  const far=bone('far_ear','head',[416,510,.3]);
  coat('far_ear',[361,503,408,437,452,438,454,525,411,535],.3,2.5,{step:1});
  const flick=q=>beat(q,.538,.019)-.61*beat(q,.569,.021);
  ear.animate(160,q=>trs(undefined,1,-12*flick(q)+6*watch(q),across));
  far.animate(160,q=>trs(undefined,1,9*flick(q-.045)-4*watch(q),across));

  const jade=bone('jade','chest',[414,656,-7.5]);
  coat('jade',[391,681,396,669,409,661,407,651,418,650,422,661,435,667,440,685,
    433,698,417,704,401,702,393,693],-7.5,2.1,{step:1});
  jade.animate(120,q=>trs(undefined,1,4.3*Math.sin(tau*4*q)+9.2*bat(q-.032)-6.8*bat(q-.082),across));
  const arm=bone('forearm','chest',[437,680,.6]);
  const wrist=[476,657,-2.2];
  const paw=bone('paw','forearm',wrist);
  blend(scene,paw,wrist,[449,682,.4],[496,640,-3.6]);
  coat('paw',[445,677,442,637,487,610,532,607,527,664,484,691,439,712],
    [[439,679,.3],wrist,[499,643,-3.9]],2.5,{step:1});
  bone('spark','paw',[496,640,-5.7]);
  arm.animate(160,q=>trs([.53*bat(q),0,.12*bat(q)],1,
    -13*watch(q)+18*bat(q)-5.8*bat(q-.046),across));
  paw.animate(160,q=>trs(undefined,1,-11*watch(q)+17*bat(q-.015),across));
  coat('chest',[305,633,363,603,439,620,450,664,444,702,407,746,391,742,381,715,348,692,342,671,313,649],
    [[325,649,-2.5],[404,682,-3.2],[420,716,-1.9]],4.6,{step:1});
  coat('root',[315,671,382,656,396,723,419,780,408,806,367,798,342,739],
    [[354,705,-3.5],[384,778,-4.2]],3.2,{step:1});
  coat('root',[217,734,227,710,239,685,255,663,277,645,345,624,439,672,466,786,438,806,241,807,227,773],
    [[265,714,-1.1],[307,783,-3.8],[425,770,3.7]],5.4,{step:1});

  const base=[231,734,3.9];
  const tail=bone('tail','root',base);
  blend(scene,tail,base,[219,715,4],[185,551,.9]);
  coat(tail.key,[90,510,200,475,270,500,290,565,293,627,274,680,260,787,119,788],
    [base,[179,667,3.2],[224,581,2.1],[127,565,.5]],4.75,{step:1});
  tail.animate(128,q=>trs([0,.56*Math.sin(tau*2*q),0],1,
    3.2*Math.sin(tau*3*q)-6*watch(q)+5*bat(q-.04),across));
  return scene.source;
}

// A play bow sinks into two planted forelegs. The hindquarters stay high
// as the white brush rolls over the back and the pendant almost touches down.
export function guardian(scene, plate) {
  const rig=carving(scene,plate);
  const {bone,coat}=rig;
  bone('root',undefined,[1080,794,0]);
  const shoulder=[1101,480,-.4];
  const chest=bone('chest','root',shoulder);
  const hinge=[855,544,-6.5];
  const head=bone('head','chest',hinge);
  const hunt=q=>beat(q,.238,.065)+beat(q,.669,.063);
  const feint=q=>beat(q,.319,.039)+.85*beat(q,.746,.034);
  chest.animate(128,q=>trs([-.26*hunt(q),0,.26*Math.sin(tau*2*q)-.45*hunt(q)],1,
    -1.58*hunt(q)+.8*feint(q),across));
  blend(scene,chest,shoulder,[1158,467,0],[948,509,-3.7]);
  head.animate(128,q=>trs([-.62*feint(q),0,.23*Math.sin(tau*3*q)],1,
    -4*hunt(q)+4.8*feint(q)+1.53*Math.sin(tau*q),across));
  const eye=gaze(rig,head,hinge,[
    [736,550,29,20,-.65,'e7914e'],[665,555,8,15,1.31,'ffa563'],
  ],[1.14,3.83,6.98]);
  coat('head',[575,565,640,566,631,491,684,448,741,417,775,411,818,448,871,479,853,490,
    912,509,882,509,925,541,902,537,923,569,895,557,909,589,871,575,894,608,
    852,591,874,634,836,623,830,640,778,618,717,659,639,676,579,631],
    [[672,607,-16.1],[742,556,-9.7],[722,480,-6.3],[840,540,-7.7],[657,549,-6.6]],9.6,{step:1,eye});
  const near=bone('near_ear','head',[813,461,-7.3]);
  coat(near.key,[747,455,791,363,831,361,861,427,874,489,825,509,782,482],-7.3,3.35,{step:1});
  const far=bone('far_ear','head',[699,450,.1]);
  coat(far.key,[642,386,674,370,761,427,726,465,669,486],.1,2.83,{step:1});
  near.animate(128,q=>trs(undefined,1,6*hunt(q+.031)-4*feint(q-.023),across));
  far.animate(128,q=>trs(undefined,1,-5.8*hunt(q)+2.7*feint(q-.019),across));

  const pendant=bone('jade','chest',[858,637,-11.9]);
  const tassel=bone('tassel','jade',[859,713,-12.4]);
  coat('tassel',[843,720,850,707,872,707,876,728,898,757,889,774,864,782,829,775,821,762],
    -12.4,2.15,{step:1});
  coat('jade',[823,674,832,652,849,643,850,628,865,630,866,642,889,650,898,670,
    894,693,876,708,846,709,827,695],-11.9,3.1,{step:1});
  bone('spark','jade',[860,676,-14.8]);
  pendant.animate(128,q=>trs(undefined,1,3.3*Math.sin(tau*3*q)+5*hunt(q-.029)-6.2*feint(q-.021),across));
  tassel.animate(128,q=>trs(undefined,1,5.4*Math.sin(tau*4*q)+8*hunt(q-.065)-8.8*feint(q-.044),across));

  coat('chest',[682,596,822,381,890,324,984,319,1059,365,1114,400,1168,497,1100,547,
    1103,573,1046,586,1035,659,1014,714,973,728,949,746,899,731,875,729,822,724,745,674],
    [[779,580,-4.9],[860,644,-5.6],[957,527,-3.9],[940,438,-2.6],[1069,415,-.3]],9.26);
  coat('root',[521,804,546,707,621,704,730,628,781,597,861,687,807,749,682,808],
    [[602,775,-4.8],[693,735,-3.6],[803,681,-1.9]],5.15);
  coat('root',[938,799,950,731,1001,699,1036,588,1132,490,1205,483,1227,565,
    1193,629,1123,720,1084,801],
    [[1005,774,-5.6],[1085,666,-5.3],[1152,569,-3.1]],6.1);

  // Follow the amber spine exactly. Everything above the back line
  // belongs to the single snow-white brush, which passes behind the ears.
  coat('root',[1010,413,1078,373,1111,366,1150,334,1197,303,1239,288,1290,286,1346,297,
    1396,319,1436,355,1467,410,1482,468,1491,516,1568,577,1624,788,1483,803,
    1451,676,1315,600,1250,561,1171,614,1111,583],
    [[1101,439,.3],[1208,468,1.9],[1351,403,-1.3],[1410,511,-2.2],[1514,614,-4],[1541,776,-5.7]],9.5);
  coat('root',[1149,567,1256,495,1347,620,1313,743,1258,785,1127,785,1128,687],
    [[1269,562,5.7],[1282,646,5.4],[1202,757,6.8]],5.4);

  const base=[1448,428,4.7];
  const plume=bone('plume','root',base);
  const bend=[1357,239,5.9];
  const tail=bone('tail','plume',bend);
  const tip=[810,214,1.4];
  blend(scene,tail,bend,[1438,403,4.2],tip);
  coat('tail',[712,195,843,35,954,17,1393,10,1521,87,1646,214,1657,386,
    1588,531,1428,553,1407,387,1225,360,1043,363,854,313,827,354,731,349],
    [base,[1546,319,4.9],bend,[1070,198,5.8],tip],8.1);
  plume.drive('unfurl',[
    [0,trs(undefined,.54,-14,across)],[.24,trs(undefined,.62,-13,across)],
    [.73,trs(undefined,1.015,1.38,across)],[1,trs()],
  ]);
  scene.source.params.unfurl.default_value=1;
  tail.animate(128,q=>trs([0,1.14*Math.sin(tau*2*q),.16*Math.sin(tau*3*q)],1,
    2.82*Math.sin(tau*2*q)+1.8*Math.sin(tau*3*q)-3.4*hunt(q-.045)+2.3*feint(q-.041),across));
  return scene.source;
}
