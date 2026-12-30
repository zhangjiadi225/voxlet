import { sweep, bead, trs, tau, tint } from '../../surface.mjs';
import { carve, sides, grin, eyes, ivory, brass, amulet } from './sculpt.mjs';
import { stance, ears } from './stance.mjs';

const coat='292445', mantle='434269', fire='ff4623';
function flame([x,y,z],t) {
  return t>.77?'ffdf63':t>.46?'ff861a': t>.18?fire:'ac0d1e';
}
export function huodou(scene,pet) {
  const rig=stance(scene,pet,{turn:44,lift:1.55,cadence:6,rear:8,hat:[1.1,1.29,1.13],
    shoulder:[.39,-.49,2.16,.58,-1.07],hip:[.483,.49,1.99,.526,1.15],
    neck:[0,-.52,1.97],skull:[0,-1.36,2.92]});
  const {root,head,trunk,child,grow,reveal}=rig;
  const coatColor=([x,y,z])=>tint(y<-.95+z*.47&&Math.abs(x)<.49?ivory:z>1.1?mantle:coat, .93+.04*Math.cos(z*12+x*3));
  carve(trunk,[[.24,.12,.03,.76],[.5,.67,-.48,1.03],[.77,.743,-.721,.981],
    [1.18,.702,-.91,.67],[1.39,.56,-.85,.438],[1.62,.11,-.52,-.31]],coatColor,.055,
    [[1.021,.233,-1.093,.462],[1.22,.663,-1.51,1.41],[1.565,.786,-1.67,1.715],
      [2.027,.808,-1.53,1.56],[2.44,.733,-1.882,.316],[2.873,.46,-1.48,-.76]]);
  rig.legs(coat,ivory,'673735');
  carve(head,[[-.722,.104,-.5,-.273],[-.59,.63,-.804,.281],[-.264,.895,-.888,.611],
    [.033,.941,-.802,.783],[.423,.8,-.667,.72],[.707,.535,-.427,.442],[.825,.023,-.06,.013]],
    ([x,y,z])=>z<-.251+.131*Math.abs(x)&&y<.17?'ffe5be':y>.33?coat:mantle,.039);
  ears(rig,head,{rim:coat,base:mantle,pink:'e56751',width:.557,height:.893,tip:fire});
  carve(head,[[-.661,.112,-.884,-.712],[-.514,.508,-1.129,-.652],[-.32,.492,-1.124,-.681],
    [-.138,.244,-.995,-.656],[-.087,.051,-.845,-.702]],ivory,.033);
  eyes(rig,head,.407,-.742,.015,.215,'c97123',1.45);
  grin(head,-1.145,-.28,.118);
  const cracks=child('ember',trunk);
  reveal(cracks,.52,.756);
  for(const s of sides)for(let k=0;k<3;k++){
    const y=.107+k*.43;
    sweep(cracks,[[s*.726,y,2.184,.012],[s*.785,y+.155,1.97,.043],
      [s*.774,y-.062,1.916,.036],[s*.757,y+.112,1.707,.031],[s*.696,y-.03,1.442,.01]],
      (p,t)=>t>.548?'ff561e':'ffb52e',.029);
  }
  const mane=child('mantle',head,[0,.21,-.333]);
  reveal(mane,.278,.643);
  const under=child('brow',head);
  reveal(under,.38,.594);
  const chest=child('bib',trunk,[0,-.804,1.39]);
  grow(chest,trs([0,-.74,1.07],1.49));
  sweep(chest,[[-.677,.493,.078,.079],[-.461,.019,-.009,.094],[0,-.162,-.083,.113],
    [.461,.019,-.009,.094],[.677,.493,.078,.079]],'db2325',.042,[0,0,1]);
  amulet(rig,chest,[0,-.174,-.091],'ffe271');
  for(const s of sides){
    sweep(head,[[s*.235,-.742,.285,.021],[s*.348,-.73,.369,.088,.053],[s*.477,-.621,.338,.023]],'ffd899',.027);
    sweep(head,[[s*.518,-.741,-.239,.017],[s*.629,-.69,-.23,.058],[s*.752,-.588,-.201,.019]],'ef9a75',.028);
    sweep(under,[[s*.162,-.881,.056,.011],[s*.433,-.833,.245,.078],[s*.682,-.668,.329,.047],
      [s*.935,-.439,.614,.01]],'ff731a',.026);
    sweep(under,[[s*.29,-1.047,-.456,.057],[s*.31,-1.073,-.574,.066],[s*.271,-1.127,-.791,.006]],'fff8d5',.032);
    for (let i=0;i<6;i++){
      const a=i/5, h=1.1-a*1.34, d=1.082+.35*Math.sin(a*2.8);
      const spikes=child('collar'+s+'_'+i,mane);
      spikes.animate(80,t=>trs([0,0,0],[1,1.02,1+.07*Math.sin(t*tau*6+i*1.56)],s*5*Math.sin(t*tau*7+i),[0,1,0]));
      sweep(spikes,[[.362*s,.14,.36-.72*a,.196],[s*(.78+.067*(i%2)),.16,h-.209,.308],
        [s*(d-.124),.44,h+.048,.193],[s*(d+.085*(i%2)),.734+.145*i,h+.344-.162*a,.129],
        [s*(d+.291-.27*a),1.246+.194*i,h+.585-.596*a+.319*(i%2),.009]],
        ([x,y,z],u)=>{
          const heat=u+.068*Math.sin(9*z-y*4)+.058*(i%2);
          if(heat>.526) return flame([x,y,z],(heat-.526)*2.13);
          const edge=Math.max(0,(heat-.262)/.264);
          return [Math.round(41+149*edge),Math.round(36-17*edge),Math.round(69-12*edge)];
        },.05);
    }
    sweep(chest,[[.38*s,.144,.123,.145],[.39*s,.048,-.348,.119],[.227*s,-.026,-.663,.01]],ivory,.047);
    const cuff=child('bracer'+s,root,[.588*s,-1.044+(s===-1?-.23:.14),.714]);
    reveal(cuff,.324,.582);
    cuff.lathe([0,0,0],[[.208,-.18],[.295,-.105],[.267,.074],[.342,.199],[.18,.207]],brass,.051,.25);
    sweep(cuff,[[0,.11,.133,.197],[.013,.278,.396,.139],[s*.134,.49,.835,.005]],flame,.049);
    for(let i=0;i<2;i++)sweep(mane,[[.29*s,.043,-.219,.24],[s*(.732-i*.28),.102,-.58,.24],
      [s*(.823-i*.317),-.082,-1.083,.188],[s*(.964-i*.277),-.112,-1.455,.01]],
      (p,t)=>t>.71?fire:t>.55?'ffa632':coat,.051);
  }
  const base=child('rump',trunk,[0,.786,.642]);
  bead(base,[0,0,0],.017,coat);
  grow(base,trs([0,.62,1.097],1.428,32));
  const brush=child('firebrand',base);
  brush.animate(128,t=>trs([0,0,0],1,31*Math.sin(t*tau*6)+9*Math.sin(t*tau*11),[0,.28,.96]));
  sweep(brush,[[0,0,0,.143],[.344,.404,.098,.313],[.879,.661,.434,.441],
    [1.136,.439,.954,.442],[1,.237,1.379,.239],[.755,.344,1.579,.015]],
  ([x,y,z],u)=>u>.58?flame([x,y,z],(u-.58)/.42):z<.27?ivory:mantle,.044);
  for (let i=0;i<4;i++){
    const lick=child('lick'+i,brush);
    lick.animate(88,t=>trs([0,0,0],[1,1,1+.085*Math.sin(tau*t*7+i*2)]));
    const x=.772+.229*i;
    sweep(lick,[[x,.492,.733,.146],[x+.061,.369,1.053,.159],
      [x-.081,.398,1.419-.101*i,.101],[x+.018,.504,1.941-.136*i,.013]],flame,.046);
  }
}
