import { sweep, loft, trs, bead, tau, tint } from '../../surface.mjs';
import { growth, hue, juvenileJump, lock, mix, sculpt, signs } from '../mesh.mjs';

export function kun(scene, pet) {
  const id = pet.id;
  const yaw = pet.yaw ?? 0;
  const S = Math.sin;
  const C = Math.cos;
  const clamp = (v, a, b) => (v < a ? a : v > b ? b : v);
  const norm = (x, y, z) => {
    const l = Math.hypot(x, y, z) || 1;
    return [x / l, y / l, z / l];
  };
  const dotN = (j, p, n, r, h) => j.dot(p, norm(n[0], n[1], n[2]), r, h);
  const joint = (suffix, parent, off = [0, 0, 0]) =>
    scene.joint(`${id}_${suffix}`, parent.key, off);

  const B_AZURE = '2f7ec4';
  const B_SKY = '5eb4e8';
  const B_CREAM = 'f7eedc';
  const B_YEL = 'f7e49e';
  const B_YEL_HI = 'fff5c8';
  const B_BLUSH = 'ea7e72';
  const B_WATER = '72bdb0';
  const B_FOAM = 'eaf7f3';

  const A_ABYSS = '102854';
  const A_LAPIS = '1c4b8e';
  const A_CERU = '3179ba';
  const A_TURQ = '4ca7b6';
  const A_IVORY = 'f2e7d2';
  const A_GOLD = 'f0c154';
  const A_GOLD_HI = 'ffe89c';
  const A_CINN = 'c83e2b';
  const A_CINN_DK = '8e2418';
  const A_JADE = '6ab5a0';
  const A_JADE_LT = 'aadcd0';
  const A_JADE_DK = '346a64';
  const A_INK = '273c48';
  const A_CLOUD = 'f4efe2';
  // One hull points towards -X. Turn it away from the front on ascent,
  // matching the juvenile's original -Y orientation before take-off.
  const root = sculpt(scene,'',{key:'shore'},pet.at,id);
  root.dot([0,0,.4],[0,0,1],.007,A_LAPIS);
  const lift=[
    [0,0,0,0,yaw],[.077,0,0,.029,yaw],[.151,0,0,-.392,yaw],[.202,0,0,-.725,yaw],
    [.241,-.086,.023,-.648,yaw],[.289,-.264,.098,-.116,yaw*.904],
    [.326,-.571,.169,.493,yaw*.835],[.372,-1.024,.396,1.127,yaw*.655],
    [.446,-1.792,.691,2.254,yaw*.466],[.52,-2.5,.95,3.45,yaw*.25],
    [.698,-2.475,2.225,6.618,0],[.85,-2.19,3.05,8.45,0],[1,-2.06,3.22,8.2,0],
  ];
  root.evolve(lift.map(([t,x,y,z,a])=>[t,[x,y,z],1,a]));
  const breaking=juvenileJump(scene,root,[[0,0],[.494,0],[.53,-.113],[.562,.426],
    [.59,.764],[.614,.863],[.632,.838],[.663,.558],[.695,-.069],[.711,-.18],[.748,.056],[.812,0],[1,0]]);
  const turn=sculpt(scene,'breach',breaking);
  turn.dot([0,0,.52],[0,0,1],.007,B_AZURE);
  turn.evolve([[0,undefined,1,90],[.2,[0,0,-.06],[1.06,1.04,.93],90],
    [.272,undefined,1,83],[.37,undefined,1,56],[.468,undefined,1,21],
    [.606,undefined,1,2],[.691,undefined,1,-3],[.868],[1]]);
  const aHull=sculpt(scene,'body',turn);
  aHull.animate(80,t=>{
    const a=tau*t;
    return trs([.076*S(a),0,.104*S(a)],1,2.41*S(a-.3),[0,1,0]);
  });
  function mount(name,parent,small,big,from=[1,1,1],to=[1,1,1]) {
    const node=sculpt(scene,name,parent);
    node.dot([0,0,0],[0,0,1],.013,A_LAPIS);
    node.evolve(growth.map(([t,w])=>[t,small.map((v,i)=>mix(v,big[i],w)),from.map((v,i)=>mix(v,to[i],w))]));
    return node;
  }
  // Paired section lines use the same topology from nose to tailstock.
  // Longitudinal ribs follow the ventral seam across every growth phase.
  const skin=(p,t,u,n)=>{
    const seam=Math.min(u,1-u);
    if(seam<.145) {
      const pleat= C((seam*66+t*.12)*Math.PI);
      return hue('bca991',B_CREAM,.822+.167*pleat+.09*n[2]);
    }
    const crest=S(t*11+u*14)*C(t*8-u*15);
    if(seam>.394)return hue(A_LAPIS,A_ABYSS,.188+.431*n[2]);
    return hue(B_SKY,A_LAPIS,(seam-.147)*10.45+.079*crest);
  };
  const keel=(node,cub,deity,gap=.105,color=skin)=>lock(node,cub,color,gap,deity,[0,0,1]);
  keel(aHull,[
    [-.96,0,.94,.56,.46],[-.42,0,.96,.88,.74],[.2,0,.94,.92,.76],
    [.58,0,.91,.803,.65],[.817,0,.91,.674,.558],
  ],[
    [-4.65,0,.05,.94,.86],[-3.45,0,.08,1.22,1.08],[-1.75,0,.06,1.28,1.1],
    [.12,0,.02,1.08,.94],[1.62,0,-.02,.84,.74],
  ],.11);
  keel(aHull,[
    [-.82,0,.58,.48,.24],[-.22,0,.42,.72,.3],[.42,0,.46,.62,.26],[.868,0,.65,.309,.146],
  ],[
    [-4.5,0,-.46,.68,.34],[-2.7,0,-.78,.96,.42],[-.6,0,-.72,.86,.38],[1.25,0,-.46,.54,.26],
  ],.107,(p,t,u,n)=>hue('ab8d71',A_IVORY,.805+.156*C(32*tau*u)+.1*n[2]));
  // The throat folds are separate ridges, registered to the underside
  // in both poses. They stay readable from the bank during the flyover.
  for(let i=-4;i<=4;i++){
    const y=.218*i,z=1-.47*y*y;
    keel(aHull,[
      [-.811,.336*y,.589-.212*z,.009,.007],[-.42,.644*y,.433-.186*z,.023,.012],
      [-.211,.706*y,.459-.271*z,.029,.021],[.376,.606*y,.503-.26*z,.026,.019],
      [.735,.277*y,.639-.171*z,.004,.004],
    ],[
      [-4.454,.548*y,-.461-.323*z,.014,.008],[-3.46,.813*y,-.661-.399*z,.041,.037],
      [-2.671,.961*y,-.781-.432*z,.052,.048],[-.632,.853*y,-.722-.389*z,.041,.041],
      [1.162,.482*y,-.474-.257*z,.008,.006],
    ],.078,(p,t,u,n)=>hue('ac8867','fff5dd',.466-.474*n[2]));
  }
  // Brass tracks, the mountain, pagoda and cloud banks emerge from the
  // back when the blowhole closes. None of these nodes carries a hull.
  const aAnim=sculpt(scene,'skyland',aHull);
  aAnim.dot([0,0,0],[0,0,1],.018,A_LAPIS);
  aAnim.evolve([[0,[0,0,.96],.008],[.326,[0,0,.86],.008],
    [.401,[0,0,.48],[.359,.321,.186]],[.487,[0,0,.264],[.66,.771,.628]],
    [.581,[0,0,.035],[.949,.937,.962]],[.651,undefined,1.017],[.724],[1]]);
  for (const s of [-1, 1]) {
    sweep(aAnim, [
      [-4.2, s * 0.98, -0.18, 0.075, 0.07],
      [-2.4, s * 1.24, 0.14, 0.09, 0.075],
      [-0.4, s * 1.12, -0.08, 0.08, 0.065],
      [1.35, s * 0.84, 0.12, 0.065, 0.055],
    ], (p, t) => tint(S(t * 18) > 0.5 ? A_GOLD_HI : A_GOLD, 1.02), 0.08, [0, 0, 1]);
  }

  const dipper = [
    [-3.75, -1.16, 0.48], [-2.95, -1.26, 0.56], [-2.12, -1.29, 0.42],
    [-1.25, -1.24, 0.24], [-0.45, -1.15, 0.38], [0.22, -1.03, 0.12], [0.92, -0.92, 0.28],
  ];
  for (const [x, y, z] of dipper) {
    dotN(aAnim, [x, y, z], [0, -0.94, 0.32], 0.12, A_GOLD);
    bead(aAnim, [x, y - 0.03, z], 0.058, A_GOLD_HI, 0.9);
    dotN(aAnim, [x, -y, z], [0, 0.94, 0.32], 0.11, A_GOLD);
  }

  for(const s of signs){
    // The two sides carry the same constellation and a cloud-scroll.
    const route=dipper.map(([x,y,z])=>[x,s*(Math.abs(y)+.012),z,.027,.028]);
    sweep(aAnim,route,'dfaf42',.046,[0,1,0]);
    for(const [x,y,z,r] of [[.027,.886,1.171,.064],[.326,.834,1.236,.045],[.591,.761,1.154,.047]]) {
      const start=[x,s*y,z], finish=[x*2,s*y*.427,z*.251];
      aHull.put(start,[0,s*.866,.5],r,B_YEL_HI,finish,[0,s*.866,.5],r);
    }
    sweep(aAnim,[
      [-3.17,s*1.11,.552,.02],[-2.81,s*1.12,.597,.054],
      [-2.54,s*1.075,.731,.067],[-2.07,s*.954,.892,.053],
      [-1.77,s*.812,.949,.037],[-1.59,s*.932,.86,.037],
      [-1.812,s*1.013,.798,.01],
    ],A_TURQ,.06,[0,1,0]);
  }
  const nose=mount('head_base',aHull,[-.78,0,1.08],[-4.35,0,.05]);
  const face=sculpt(scene,'head',nose);
  face.animate(80,t=>trs([0,0,.025*S(tau*t+.5)],1,2.4*S(tau*t+.5),[0,1,0]));
  keel(face,[
    [.24,0,-.06,.76,.62],[-.1,0,.02,.84,.66],[-.45,0,-.01,.66,.48],
    [-.68,0,-.1,.35,.24],[-.74,0,-.11,.012,.02],
  ],[
    [.45,0,.04,1.02,.92],[-.85,0,.14,.98,.88],[-2.15,0,.12,.78,.65],
    [-3.12,0,.02,.44,.34],[-3.56,0,-.05,.014,.02],
  ],.076);
  const bHead=sculpt(scene,'smile',face);
  bHead.evolve([[0,undefined,1,-90],[.247,undefined,1,-90],[.313,undefined,[1,1.236,.92],-90],
    [.369,undefined,[.654,1.296,.49],-90],[.449,undefined,.009,-90],[1,undefined,.009,-90]]);
  sweep(bHead, [
    [-0.56, -0.02, -0.24, 0.15, 0.11],
    [-0.36, -0.46, -0.29, 0.17, 0.13],
    [0, -0.65, -0.26, 0.18, 0.13],
    [0.36, -0.46, -0.29, 0.17, 0.13],
    [0.56, -0.02, -0.24, 0.15, 0.11],
  ], (p, t) => tint(B_CREAM, 0.95 + 0.08 * S(t * Math.PI)), 0.048, [0, 0, 1]);

  bead(bHead, [0, -0.5, 0.33], 0.065, A_JADE_LT, 0.7);
  for (const s of [-1, 1]) {
    sweep(bHead, [
      [s * 0.07, -0.51, 0.34, 0.028, 0.022],
      [s * 0.24, -0.48, 0.4, 0.032, 0.022],
      [s * 0.44, -0.36, 0.36, 0.022, 0.018],
    ], () => B_YEL_HI, 0.04, [0, 0, 1]);
    sweep(bHead, [
      [s * 0.42, -0.47, 0.15, 0.042, 0.028],
      [s * 0.56, -0.36, 0.18, 0.048, 0.03],
      [s * 0.67, -0.2, 0.12, 0.034, 0.024],
    ], () => tint(B_YEL, 1.02), 0.042, [0, 0, 1]);
    sweep(bHead, [[0,-.753,-.147,.016], [s*.181,-.74,-.115,.021],[s*.277,-.697,-.05,.009]], '13274c', .017,[0,0,1]);
    // The same iris travels around the growing snout; its two highlights
    // contract into the gold limbus of the adult eye.
    const pivot=sculpt(scene,'orbit_'+(s+1),face);
    pivot.dot([0,0,0],[0,0,1],.016,'10234d');
    pivot.evolve(growth.map(([t,w])=>[t,[mix(-.591,-1.56,w),-s*mix(.47,.846,w),mix(.03,.08,w)],
      mix(1,1.083,w),mix(-90+s*25,s>0?-13:-167,w)]));
    const eye=sculpt(scene,'eye_'+(s+1),pivot);
    eye.animate(144,t=>trs([0,0,0],[1,1,Math.min(1,.09+Math.abs(C(2*tau*t+.13))*35)]));
    bead(eye,[0,0,0],.177,'10234d');
    bead(eye,[0,-.033,.023],.145,'07142d');
    dotN(eye,[0,-.157,-.079],[0,-1,-.06],.073,'3faeda');
    bead(eye,[-.055,-.163,.06],.055,'fffdf8',.62);
    bead(eye,[.045,-.16,-.066],.026,B_YEL_HI,.63);
    bead(bHead,[s*.591,-.59,-.156],.081,B_BLUSH);
    const iris=sculpt(scene,'iris_'+(s+1),eye);
    iris.evolve([[0,undefined,.011],[.31,undefined,.011],[.453,undefined,.686],[.561],[1]]);
    bead(iris,[0,-.059,0],.167,'f6bf48',.58);
    bead(iris,[0,-.158,0],.089,'091228');
    bead(iris,[-.041,-.212,.052],.043,'fffbe8',.95);
  }
  const aHead=sculpt(scene,'a_head',face);
  aHead.evolve([[0,undefined,.009],[.303,undefined,.009],[.397,undefined,[.382,.45,.393]],
    [.472,undefined,[.709,.796,.772]],[.598,undefined,.977],[.69],[1]]);
  bead(aHead, [-1.92, 0, 0.74], 0.11, A_JADE_LT, 0.85);
  sweep(aHead, [
    [-2.28, 0, 0.64, 0.16, 0.06],
    [-1.92, 0, 0.78, 0.22, 0.075],
    [-1.4, 0, 0.86, 0.14, 0.06],
  ], (p, t) => tint(t < 0.5 ? A_GOLD : A_CINN, 1.04), 0.052, [0, 0, 1]);

  for (const s of [-1, 1]) {
    sweep(aHead, [
      [-2.35, s * 0.58, 0.38, 0.1, 0.07],
      [-1.58, s * 0.82, 0.46, 0.13, 0.08],
      [-0.7, s * 0.94, 0.52, 0.11, 0.07],
      [0.05, s * 0.98, 0.4, 0.06, 0.045],
    ], (p, t) => tint(t > 0.68 ? A_GOLD : A_CERU, 1.02), 0.06, [0, 0, 1]);
    sweep(aHead, [
      [-1.12, s * 0.46, 0.76, 0.13, 0.11],
      [-0.45, s * 0.62, 1.18, 0.1, 0.09],
      [0.42, s * 0.74, 1.48, 0.07, 0.065],
      [1.18, s * 0.8, 1.62, 0.03, 0.03],
    ], (p, t) => tint(t < 0.48 ? A_JADE : t < 0.78 ? A_GOLD : A_GOLD_HI, 0.95 + 0.14 * t), 0.056, [0, 1, 0]);
    sweep(aHead, [
      [-1.82, s * 0.86, 0.22, 0.042, 0.03],
      [-1.56, s * 0.94, 0.26, 0.045, 0.032],
      [-1.26, s * 0.94, 0.16, 0.038, 0.026],
    ], () => A_GOLD, 0.046, [0, 0, 1]);
    sweep(aHead, [
      [-1.34, s * 0.94, 0.07, 0.048, 0.032],
      [-0.95, s * 1.02, 0.12, 0.04, 0.028],
      [-0.56, s * 1.04, 0.2, 0.024, 0.018],
    ], () => A_CINN, 0.046, [0, 0, 1]);
  }

  const aJaw = joint('a_jaw', aHead, [-0.25, 0, -0.46]);
  aJaw.animate(80, t => trs([0, 0, 0], 1, 2.8 * S(tau * t + 0.9) - 1.5, [0, 1, 0]));
  sweep(aJaw, [
    [0.32, 0, 0.02, 0.82, 0.34],
    [-1.1, 0, -0.06, 0.72, 0.3],
    [-2.35, 0, -0.02, 0.48, 0.2],
    [-3.1, 0, 0.04, 0.14, 0.08],
  ], (p, t) => tint(p[2] > 0.08 ? A_GOLD : A_IVORY, clamp(0.88 + 0.1 * C(p[1] * 18), 0.78, 1.08)), 0.088, [0, 0, 1]);
  for (const s of [-1, 1]) {
    sweep(aJaw, [
      [-2.7, s * 0.42, 0.22, 0.06, 0.05],
      [-1.55, s * 0.95, 0.06, 0.052, 0.042],
      [-0.15, s * 1.32, -0.24, 0.042, 0.035],
      [1.15, s * 1.48, -0.1, 0.022, 0.02],
    ], (p, t) => tint(t > 0.7 ? A_GOLD_HI : A_GOLD, 1.02), 0.054, [0, 0, 1]);
  }

  const spoutBase=sculpt(scene,'blowhole',aHull);
  spoutBase.dot([0,0,0],[0,0,1],.012,B_AZURE);
  spoutBase.evolve([[0,[-.28,0,1.66],1,-90],[.142,[-.28,0,1.651],1.11,-90],
    [.218,[-.294,0,1.618],[1.24,.93,.72],-90],[.296,[-.36,0,1.439],[.67,.526,.23],-90],
    [.345,[-.411,0,1.204],.007,-90],[1,[0,0,0],.007,-90]]);
  const bSpout=joint('b_spout',spoutBase);
  bSpout.animate(80, t => {
    const dip=Math.max(0,1-Math.abs(t-.618)/.094);
    const burst=Math.max(0,1-Math.abs(t-.753)/.065);
    const k=1+.11*S(2*tau*t)-.706*dip+.714*burst;
    return trs([0, 0, 0.03 * S(2 * tau * t)], [1 / Math.sqrt(k), 1 / Math.sqrt(k), k]);
  });
  sweep(bSpout, [
    [0, 0, -0.04, 0.07, 0.07],
    [0, -0.02, 0.36, 0.055, 0.055],
    [0, -0.03, 0.76, 0.075, 0.075],
  ], (p, t) => tint(t > 0.55 ? B_FOAM : B_WATER, 1.05), 0.046, [0, 1, 0]);
  for (const s of [-1, 1]) {
    sweep(bSpout, [
      [0, -0.03, 0.7, 0.06, 0.06],
      [s * 0.24, -0.06, 0.86, 0.085, 0.075],
      [s * 0.48, -0.04, 0.72, 0.065, 0.055],
      [s * 0.58, 0, 0.52, 0.028, 0.028],
    ], (p, t) => tint(t < 0.6 ? B_FOAM : B_WATER, 1.04), 0.046, [0, 1, 0]);
    bead(bSpout, [s * 0.32, -0.09, 0.88], 0.032, B_FOAM, 0.6);
    bead(bSpout, [s * 0.62, 0.02, 0.44], 0.026, A_JADE_LT, 0.5);
  }

  // While the whale breaks the surface the foam stays at its original
  // waterline. Only the concentric wake collapses back into the pool.
  const wake=sculpt(scene,'wake',root);
  wake.dot([0,0,0],[0,0,1],.004,B_WATER);
  const rings=[[1,1],[1,1],[1.047,.879],[.978,.797],[.938,.689],[1.176,1.219],[1.272,.64],[.028,.027]];
  wake.evolve([...rings.map(([span,height],i)=>{
    const [t,x,y,z,yawDeg]=lift[i],angle=yawDeg*Math.PI/180;
    // Invert the rising root at each key to keep the pool under the cub.
    return [t,[-x*C(angle)-y*S(angle),x*S(angle)-y*C(angle),-z],[span,span,height]];
  }),[.401,[0,0,.468],.007],[1,[0,0,0],.007]]);
  const bWater=joint('b_water',wake);
  bWater.animate(80, t => {
    const splash=Math.max(0,1-Math.abs(t-.719)/.057);
    const k=1+.035*S(tau*t)+.242*splash;
    return trs(undefined,[k,k,1+1.09*splash],4*S(tau*t),[0,0,1]);
  });
  loft(bWater, [
    [0, 1.38, 1.46, 0.06, 0],
    [0.09, 1.48, 1.54, 0.06, 0],
    [0.18, 1.32, 1.38, 0.05, 0],
    [0.26, 0.92, 0.98, 0.04, 0],
  ], (p, t) => {
    const crest = S(Math.atan2(p[1], p[0]) * 6);
    return tint(t > 0.62 || crest > 0.65 ? B_FOAM : B_WATER, 0.86 + 0.2 * t);
  }, 0.07);
  for (let i = 0; i < 4; i++) {
    const a = (i + 0.35) * (tau / 4);
    const ca = C(a), sa = S(a);
    sweep(bWater, [
      [ca * 1.15, sa * 1.2, 0.14, 0.14, 0.1],
      [ca * 1.38 - sa * 0.22, sa * 1.42 + ca * 0.22, 0.28, 0.11, 0.09],
      [ca * 1.46 - sa * 0.42, sa * 1.5 + ca * 0.42, 0.2, 0.05, 0.05],
    ], (p, t) => tint(t > 0.45 ? B_FOAM : B_WATER, 1.04), 0.058, [0, 0, 1]);
  }

  const lumbar=mount('lumbar',aHull,[.74,0,.898],[1.35,0,0]);
  const aMid=sculpt(scene,'a_spine_mid',lumbar);
  aMid.animate(80,t=>trs(undefined,1,4.2*S(tau*t-.75),[0,1,0]));
  keel(aMid,[
    [-.092,0,.009,.759,.648],[.091,0,.023,.665,.542],[.27,0,.051,.48,.389],[.423,0,.097,.355,.31],
  ],[
    [-.35,0,0,.9,.78],[.85,0,-.02,.72,.64],[2.05,0,-.04,.54,.5],[2.95,0,-.04,.44,.42],
  ],.101);
  keel(aMid,[
    [-.69,0,.719,.11,.14],[-.39,0,.881,.07,.2],[-.06,0,.986,.045,.14],[.141,0,.826,.03,.07],
  ],[
    [.35,0,.62,.12,.18],[1.1,0,.98,.08,.34],[1.95,0,1.18,.055,.24],[2.55,0,.72,.04,.1],
  ],.07,(p,t)=>hue(A_CERU,A_GOLD,t*2.02));
  const aft=sculpt(scene,'rivercloud',aMid);
  aft.dot([0,0,0],[0,0,1],.008,A_LAPIS);
  aft.evolve([[0,undefined,.007],[.385,undefined,.007],[.469,undefined,.573],
    [.624,undefined,.978],[.691],[1]]);
  for (const s of [-1, 1]) {
    dotN(aft, [1.2, s * 0.68, 0.2], [0, s * 0.92, 0.35], 0.1, A_GOLD);
    dotN(aft, [2.15, s * 0.52, 0.15], [0, s * 0.94, 0.32], 0.085, A_GOLD_HI);
  }
  const tailBase=mount('tail_stock',aMid,[.32,0,.061],[2.75,0,-.04]);
  const aTail=sculpt(scene,'a_tail',tailBase);
  aTail.animate(80,t=>trs(undefined,1,7.5*S(tau*t-1.45),[0,1,0]));
  keel(aTail,[[-.1,0,-.02,.42,.36],[.24,0,.2,.32,.28],[.5,0,.52,.2,.18]],
    [[-.25,0,0,.46,.44],[.95,0,.14,.34,.34],[2.12,0,.32,.22,.24]],.086);
  keel(aTail,[[0,0,.181,.01,.032],[.211,0,.291,.02,.036],[.441,0,.496,.022,.022]],
    [[.15,0,.36,.06,.16],[1.15,0,.56,.045,.18],[1.9,0,.6,.03,.09]],.071,
    (p,t)=>hue(A_TURQ,A_GOLD,t));
  const hinge=mount('flukes',aTail,[.48,0,.52],[2.05,0,.32]);
  const fl=sculpt(scene,'fluke',hinge);
  fl.animate(80,t=>trs(undefined,1,11*S(tau*t-2.15),[0,1,0]));
  for(const s of signs){
    const zK=s<0?-.42:.72;
    keel(fl,[
      [-.04,0,0,.16,.07],[.14,s*.34,.16,.24,.055],[.28,s*.66,.36,.18,.04],[.26,s*.82,.48,.05,.025],
    ],[
      [0, s * 0.06, 0, 0.42, 0.12],
      [0.65, s * 1.05, zK * 0.68, 0.78, 0.085],
      [1.35, s * 1.98, zK * 1.38, 0.56, 0.06],
      [1.76, s * 2.38, zK * 1.66, 0.14, 0.035],
    ],.087,(p,t,u,n)=>{
      const band=S(t*10+p[0]*2.2);
      return t>.76||band>.8?A_GOLD:t<.36?B_AZURE:t<.62?A_CERU:A_JADE;
    });
    keel(fl,[[0,s*.024,.032,.017],[.154,s*.41,.228,.023],[.287,s*.68,.413,.031],[.293,s*.869,.506,.015]],
      [[.08,s*.18,zK*.1,.08,.055],[.72,s*1.18,zK*.75,.075,.05],[1.42,s*2.12,zK*1.46,.065,.042],
        [1.79,s*2.42,zK*1.68,.035,.025]],.069,A_GOLD_HI);
  }

  const buildWingFin=(suffix,suffix2,s)=>{
    const zDrop=s<0?-1.45:-.78;
    const base=mount(suffix+'_base',aHull,[-.22,s*.78,.66],[-2.45,s*1.05,s<0?-.35:-.22]);
    const f1=sculpt(scene,suffix,base);
    f1.animate(80,t=>trs(undefined,1,s*9.9*S(tau*t+.2),[1,0,0]));
    keel(f1,[
      [0,0,0,.22,.12],[.08,s*.42,-.04,.34,.08],[.17,s*.74,-.072,.297,.064],
      [.221,s*.876,-.078,.241,.057],[.28,s*1.1,-.06,.08,.032],
    ],[
      [0, -s * 0.14, 0.06, 0.6, 0.16],
      [1.05, s * 0.58, zDrop * 0.28, 0.84, 0.1],
      [2.45, s * 1.22, zDrop * 0.62, 0.64, 0.075],
      [3.82, s * 1.62, zDrop * 0.9, 0.32, 0.05],
      [4.52, s * 1.76, zDrop, 0.09, 0.03],
    ],.093,(p,t,u,n)=>t>.789||S(t*12+p[0]*1.8)>.773?A_GOLD:t<.227?B_SKY:hue(A_CERU,A_TURQ,t));
    keel(f1,[[0,0,.019,.033],[.095,s*.448,.023,.047],[.246,s*.853,-.02,.027],[.278,s*1.105,-.042,.019]],
      [[.12,s*.08,.02,.09,.065],[1.25,s*.82,zDrop*.32,.085,.055],[2.7,s*1.45,zDrop*.68,.07,.045],
        [4.54,s*1.78,zDrop,.035,.025]],.066,A_GOLD_HI);
    keel(f1,[[0,s*.191,.063,.078,.034],[.071,s*.439,.038,.263,.059],[.19,s*.819,-.018,.213,.049],[.281,s*1.087,-.033,.018,.012]],
      [[.386,s*.079,.068,.028],[1.802,s*.946,zDrop*.462+.082,.076],[3.69,s*1.631,zDrop*.856+.058,.061],
        [4.453,s*1.764,zDrop+.044,.009]],.062,(p,t)=>hue(B_YEL,B_YEL_HI,t));
    const secondary=mount(suffix2+'_base',f1,[.182,s*.21,-.029],[1.1,s*.24,s<0?-.26:.08],[.037,.297,.119]);
    const f2=joint(suffix2,secondary);
    f2.animate(80, t => trs([0, 0, 0.05 * S(tau * t - 0.6)], 1, s * 9 * S(tau * t - 0.8), [1, 0, 0]));
    for (const [dx, dy, dz, len] of [[0, 0, 0, 2.75], [0.85, s * 0.28, s < 0 ? -0.32 : 0.06, 2.25]]) {
      sweep(f2, [
        [dx, dy, dz, 0.32, 0.055],
        [dx + len * 0.45, dy + s * 0.42, dz + zDrop * 0.28, 0.28, 0.045],
        [dx + len, dy + s * 0.66, dz + zDrop * 0.44, 0.055, 0.024],
      ], (p, t) => tint(t > 0.68 ? A_GOLD : t > 0.35 ? A_JADE_LT : A_TURQ, 1.02), 0.072, [0, 0, 1]);
      bead(f2, [dx + len, dy + s * 0.66, dz + zDrop * 0.44], 0.052, A_GOLD_HI, 0.78);
    }
  };
  buildWingFin('a_fin_fl', 'a_fin_fl2', -1);
  buildWingFin('a_fin_fr', 'a_fin_fr2', 1);

  for (const [suffix, s] of [['a_fin_vl', -1], ['a_fin_vr', 1]]) {
    const vf = joint(suffix, aft, [0.55, s * 0.68, -0.52]);
    vf.animate(80, t => trs([0, 0, 0], 1, s * 9 * S(tau * t - 1.0), [1, 0, 0]));
    sweep(vf, [
      [0, 0, 0, 0.26, 0.06],
      [0.85, s * 0.38, -0.34, 0.32, 0.048],
      [1.82, s * 0.62, -0.68, 0.16, 0.035],
      [2.28, s * 0.66, -0.78, 0.045, 0.022],
    ], (p, t) => tint(t > 0.7 ? A_GOLD : A_JADE, 0.96 + 0.12 * t), 0.072, [0, 0, 1]);
  }

  const ridge = joint('a_ridge_base', aAnim, [-1.05, 0, 0.86]);
  const jadeRock = (p, t, c) => {
    const strata = S(p[2] * 14 + p[0] * 3);
    if (strata > 0.86 && t > 0.25 && t < 0.82) return tint(A_GOLD, 0.98);
    if (t > 0.84) return tint(A_JADE_LT, 1.08);
    const col = strata < -0.35 ? A_INK : t > 0.45 ? A_JADE : A_JADE_DK;
    return tint(col, clamp(0.82 + 0.26 * t + 0.08 * c, 0.68, 1.18));
  };
  sweep(ridge, [
    [-2.35, 0, -0.05, 0.54, 0.22],
    [-1.05, 0, 0.12, 0.92, 0.34],
    [0.45, 0, 0.06, 0.82, 0.3],
    [1.92, 0, -0.08, 0.44, 0.18],
  ], (p, t, c) => tint(p[2] > 0.18 ? A_JADE : A_INK, 0.86 + 0.18 * p[2] + 0.08 * c), 0.095, [0, 0, 1]);

  const peakMain = joint('a_peak_main', ridge, [-0.55, 0.06, 0.1]);
  loft(peakMain, [
    [-0.14, 0.78, 0.62, 0, 0],
    [0.24, 0.7, 0.54, 0.02, -0.04],
    [0.6, 0.58, 0.46, 0.04, -0.08],
    [0.94, 0.62, 0.48, 0.02, -0.04],
    [1.28, 0.42, 0.34, 0.06, 0.04],
    [1.58, 0.22, 0.19, 0.08, 0.1],
    [1.76, 0.06, 0.06, 0.09, 0.12],
  ], jadeRock, 0.082);
  loft(peakMain, [
    [-0.12, 0.48, 0.4, 0.18, 0.52],
    [0.36, 0.42, 0.34, 0.2, 0.58],
    [0.84, 0.3, 0.24, 0.22, 0.64],
    [1.28, 0.08, 0.08, 0.22, 0.68],
  ], jadeRock, 0.082);

  const peakFore = joint('a_peak_fore', ridge, [-1.7, -0.1, -0.02]);
  loft(peakFore, [
    [-0.12, 0.58, 0.46, 0, 0],
    [0.32, 0.52, 0.4, -0.02, -0.08],
    [0.74, 0.38, 0.3, -0.03, -0.18],
    [1.1, 0.22, 0.18, -0.02, -0.24],
    [1.34, 0.06, 0.06, -0.01, -0.26],
  ], (p, t, c) => (S(p[2] * 11 - p[0] * 6) > 0.78 ? tint(A_CINN, 0.92) : jadeRock(p, t, c)), 0.082);

  const peakAft = joint('a_peak_aft', ridge, [0.98, 0.1, -0.06]);
  loft(peakAft, [
    [-0.12, 0.56, 0.46, 0, 0],
    [0.36, 0.48, 0.38, 0.02, 0.05],
    [0.86, 0.36, 0.28, 0.04, 0.12],
    [1.28, 0.2, 0.16, 0.05, 0.18],
    [1.56, 0.055, 0.055, 0.06, 0.2],
  ], jadeRock, 0.082);
  loft(peakAft, [
    [-0.1, 0.38, 0.32, -0.12, 0.56],
    [0.42, 0.28, 0.24, -0.14, 0.64],
    [0.86, 0.16, 0.14, -0.14, 0.72],
    [1.14, 0.05, 0.05, -0.14, 0.76],
  ], jadeRock, 0.08);
  sweep(peakAft, [
    [-0.98, -0.08, 0.64, 0.075, 0.045],
    [-0.5, -0.05, 0.84, 0.08, 0.05],
    [-0.04, 0.02, 0.66, 0.075, 0.045],
  ], (p, t) => tint(p[2] > 0.76 ? A_GOLD : A_CINN, 1.02), 0.052, [0, 0, 1]);

  // Bring the eaves clear of the ridgeline instead of burying the
  // columns inside the summit; the hillside still cradles the terrace.
  loft(peakMain,[[1.02,.35,.386,-.12,-.042],[1.307,.586,.459,-.326,-.084],
    [1.426,.613,.477,-.369,-.085],[1.495,.656,.514,-.376,-.085]],
    (p,t)=>t>.866?A_GOLD:t>.654?A_JADE_LT:A_JADE_DK,.062);
  const pav = joint('a_pavilion', peakMain, [-.085,-.456,1.491]);
  pav.box([0, 0, 0.05], [.864,.636,.102], A_JADE_LT, 0.052);
  for (const px of [-.287,.287]) {
    for (const py of [-.215,.215]) {
      pav.box([px, py, 0.24], [.074,.074,.314], A_CINN, 0.046);
    }
  }
  bead(pav, [0, -0.04, 0.26], 0.089, A_GOLD_HI, 1.0);
  loft(pav, [
    [.355,.651,.57],
    [.431,.549,.453],
    [.614,.274,.229],
  ], (p, t) => tint(t < 0.24 ? A_GOLD : t > 0.7 ? A_CINN_DK : A_CINN, 1.04), 0.048);
  loft(pav, [
    [.646,.431,.379],
    [.754,.311,.267],
    [.859,.106,.107],
    [.952,.033,.033],
  ], (p, t) => tint(t < 0.2 ? A_GOLD_HI : A_CINN, 1.04), 0.046);
  bead(pav,[0,0,.982],.059,A_GOLD_HI,.9);
  for(const s of signs)for(const w of signs){
    sweep(pav,[[s*.231,w*.198,.437,.052],[s*.393,w*.316,.4,.058],
      [s*.596,w*.491,.486,.035],[s*.668,w*.531,.552,.008]],
      (p,t)=>t>.71?A_GOLD_HI:A_CINN_DK,.044,[0,0,1]);
    bead(pav,[s*.543,w*.46,.392],.039,A_GOLD,.69);
  }

  const pines = joint('a_pines', ridge, [0, 0, 0.14]);
  pines.animate(80, t => trs([0, 0, 0], 1, 2.2 * S(tau * t + 0.7), [0, 1, 0]));
  for (const [bx, by, bz, lean, h, cinn] of [
    [-1.42, -0.22, 0.62, -0.28, 0.46, true],
    [-0.18, -0.34, 0.78, 0.24, 0.42, false],
    [0.74, -0.18, 0.68, 0.22, 0.44, true],
  ]) {
    sweep(pines, [
      [bx, by, bz, 0.055, 0.05],
      [bx + lean * 0.5, by - 0.04, bz + h * 0.55, 0.042, 0.038],
      [bx + lean, by - 0.06, bz + h, 0.03, 0.028],
    ], () => A_INK, 0.052, [0, 1, 0]);
    for (const [dx, dz, rw] of [[0, 0, 0.28], [lean * 0.42, 0.1, 0.22]]) {
      const cx = bx + lean + dx;
      const cz = bz + h + dz;
      loft(pines, [
        [cz - 0.06, rw * 0.7, rw * 0.56, by - 0.06, cx],
        [cz + 0.02, rw, rw * 0.82, by - 0.06, cx],
        [cz + 0.1, rw * 0.65, rw * 0.52, by - 0.06, cx],
        [cz + 0.14, 0.06, 0.05, by - 0.06, cx],
      ], (p, t) => tint(cinn && t > 0.58 ? A_CINN : t > 0.55 ? A_JADE : A_JADE_DK, 0.94 + 0.16 * t), 0.058);
    }
  }

  for(const s of signs) {
    sweep(pines,[[s*.137,.07,.273,.145],[s*.543,.317,.536,.201],
      [s*.716,.485,.693,.153],[s*1.207,.654,.806,.012]],
      (p,t)=>t>.75?A_JADE:t>.475?A_JADE_DK:A_INK,.068,[0,0,1]);
  }
  const cascade = joint('a_cascade', ridge, [-0.36, -0.56, 0.72]);
  cascade.animate(80, t => trs([0, 0, 0.03 * S(2 * tau * t)], [1, 1, 1 + 0.04 * S(2 * tau * t)]));
  sweep(cascade, [
    [0, 0.08, 0.22, 0.042, 0.14],
    [0.03, -0.1, -0.26, 0.048, 0.17],
    [0.06, -0.24, -0.84, 0.055, 0.22],
  ], (p, t) => tint(S(t * 16) > 0.25 ? B_FOAM : A_JADE_LT, 1.04), 0.058, [1, 0, 0]);
  sweep(cascade, [
    [-0.36, -0.26, -0.88, 0.14, 0.1],
    [0.08, -0.34, -0.94, 0.2, 0.14],
    [0.54, -0.28, -0.84, 0.12, 0.09],
  ], (p, t) => tint(t < 0.7 ? B_FOAM : A_JADE_LT, 1.02), 0.064, [0, 0, 1]);
  for (const [x, y, z] of [[-0.12, -0.38, -0.78], [0.22, -0.4, -0.86], [0.06, -0.32, -0.58]]) {
    bead(cascade, [x, y, z], 0.042, B_FOAM, 0.65);
  }

  const cloudMtn = joint('a_cloud_mtn', ridge, [0.05, -0.06, 0.68]);
  cloudMtn.animate(80, t => trs([0.18 * S(tau * t), 0.05 * C(tau * t) - 0.05, 0.05 * S(tau * t + 0.8)], 1));
  sweep(cloudMtn, [
    [-2.45, -0.52, -0.06, 0.16, 0.12],
    [-1.4, -0.74, 0.12, 0.26, 0.17],
    [-0.25, -0.68, 0.22, 0.22, 0.15],
    [0.95, -0.52, 0.08, 0.24, 0.16],
    [1.95, -0.34, 0.18, 0.12, 0.09],
  ], (p, t) => tint(p[2] < -0.02 ? A_GOLD : t > 0.72 ? A_JADE_LT : A_CLOUD, 0.94 + 0.12 * t), 0.078, [0, 0, 1]);
  sweep(cloudMtn, [
    [-1.85, 0.62, 0.34, 0.15, 0.11],
    [-0.3, 0.74, 0.56, 0.24, 0.16],
    [1.25, 0.62, 0.42, 0.22, 0.14],
    [2.35, 0.4, 0.22, 0.1, 0.08],
  ], (p, t) => tint(t < 0.25 ? A_JADE_LT : A_CLOUD, 0.96 + 0.1 * t), 0.082, [0, 0, 1]);

  for(const s of signs) {
    sweep(cloudMtn,[[s*1.723,-.417,.017,.06,.065],[s*1.334,-.739,.121,.125,.083],
      [s*.988,-.743,.299,.119,.079],[s*.829,-.678,.257,.09,.063],
      [s*.88,-.696,.157,.033,.027]],A_CLOUD,.063,[0,1,0]);
  }
  const halo = joint('a_halo', aAnim, [-3.85, 0.58, 1.05]);
  halo.animate(80, t => trs([0.1 * S(tau * t), 0, 0.08 * C(tau * t) - 0.08], 1, 3.2 * S(tau * t + 0.4), [0, 1, 0]));
  sweep(halo, [
    [-1.35, -0.08, -0.18, 0.055, 0.15],
    [-0.45, 0.12, 1.12, 0.06, 0.22],
    [1.35, 0.26, 2.49, 0.062, 0.24],
    [3.55, 0.22, 2.33, 0.058, 0.21],
    [5.45, 0.1, 1.24, 0.05, 0.16],
    [6.75, 0.02, 1.48, 0.028, 0.08],
  ], (p, t, c, sn) => tint(Math.abs(sn) > 0.78 ? A_GOLD : t > 0.85 ? A_GOLD_HI : A_CINN, 0.96 + 0.12 * c), 0.072, [0, 1, 0]);

  const cloudFore = joint('a_cloud_fore', aAnim, [-5.1, -0.42, -1.16]);
  cloudFore.animate(80, t => trs([0.22 * S(tau * t + 0.3), 0, 0.08 * S(tau * t)], 1));
  sweep(cloudFore, [
    [-1.55, -0.18, -0.06, 0.14, 0.1],
    [-0.65, -0.34, -0.18, 0.3, 0.19],
    [0.55, -0.26, -0.26, 0.28, 0.17],
    [1.65, -0.1, -0.14, 0.18, 0.12],
    [2.3, 0.04, -0.02, 0.08, 0.06],
  ], (p, t) => tint(p[2] < -0.32 ? A_GOLD : t < 0.3 ? A_JADE_LT : A_CLOUD, 0.94 + 0.12 * t), 0.082, [0, 0, 1]);

  const cloudAft = joint('a_cloud_aft', aft, [2.05, 0.54, 0.88]);
  cloudAft.animate(80, t => trs([0.16 * S(tau * t - 0.9), 0, 0.1 * C(tau * t - 0.9) - 0.1], 1));
  sweep(cloudAft, [
    [-1.25, 0.08, -0.08, 0.14, 0.1],
    [-0.25, 0.22, 0.14, 0.26, 0.16],
    [0.95, 0.18, 0.32, 0.24, 0.15],
    [2.15, 0.06, 0.24, 0.16, 0.1],
    [2.85, -0.04, 0.38, 0.07, 0.05],
  ], (p, t) => tint(t > 0.78 ? A_GOLD : t < 0.32 ? A_JADE_LT : A_CLOUD, 0.95 + 0.12 * t), 0.082, [0, 0, 1]);
  for (const [x, y, z, r] of [[-0.65, -0.1, 0.45, 0.065], [0.42, 0.02, 0.68, 0.075], [1.45, -0.06, 0.62, 0.06], [2.35, -0.12, 0.76, 0.052]]) {
    bead(cloudAft, [x, y, z], r, A_GOLD_HI, 0.95);
  }
}
