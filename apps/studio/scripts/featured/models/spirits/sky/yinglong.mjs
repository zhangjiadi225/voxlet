import {sweep, loft, trs, bead, tau, tint} from '../../surface.mjs';

import { columns, growth, hue, juvenileJump, lock, mesh, measured, mix, sculpt, signs, strand } from '../mesh.mjs';

const norm = (x, y, z) => {
  const l = Math.hypot(x, y, z) || 1;
  return [x / l, y / l, z / l];
};

const lerpP = (pts, t, k) => {
  const u = Math.max(0, Math.min(1, t)) * (pts.length - 1);
  const i = Math.min(pts.length - 2, u | 0), f = u - i;
  const a = pts[i][k] ?? pts[i][3], b = pts[i + 1][k] ?? pts[i + 1][3];
  return a + (b - a) * f;
};

const sref = (pts, pref = [0, 1, 0]) => {
  const ok = r => pts.every((p, i) => {
    if (!i) return true;
    const q = pts[i - 1], dx = p[0] - q[0], dy = p[1] - q[1], dz = p[2] - q[2];
    const l = Math.hypot(dx, dy, dz) || 1;
    return Math.abs((dx * r[0] + dy * r[1] + dz * r[2]) / l) < 0.92;
  });
  return ok(pref) ? pref : ok([0, 0, 1]) ? [0, 0, 1] : [1, 0, 0];
};

const sw = (j, pts, col, sp, ref = [0, 1, 0]) => sweep(j, pts, col, sp, sref(pts, ref));

const jade='319e83', ink='151329';
const mirror = (pts,s) => pts.map(([x,...rest])=>[s*x,...rest]);
const side = s=>s<0?'left':'right';
const jadeCol = (p,t,c,s) => {
  if (s < -.69) return hue('f4b754','ffe291',.52+c*.346);
  return hue('16483d','68c8a4',.63+.26*c-.24*s);
};
const wingMemCol = (u,t) => {
  if (t>.96 || Math.abs(u-.5)>.481) return 'a33421';
  if (t>.891) return hue('ed6824','bf341a',u);
  return hue('db4b10','ffd06b',.13+Math.sin(Math.PI*u)*.846-.465*t);
};
const antlerCol = (p,t) => hue('a71833','ff8765',t);
const maneCol = (p,t,c) => t>.693?hue('f5bd4a','ea4729',(t-.693)*3.1):hue('196d62','88d6aa',t+.25*c);
const clawCol = (p,t) => hue('d99c44','fff1cd',t*1.36);

// A taut, curved membrane spans each pair of moving wing fingers. Both
// sides use the same strip, so the edge remains thin at grazing angles.
function addWingBay(j,a,b,col,spacing,billow) {
  const trace=(path,t)=>[0,1,2].map(k=>lerpP(path,t,k));
  const n=a.length-1;
  for (let k=0;k<n;k++) {
    const length=path=>Math.hypot(...[0,1,2].map(d=>path[k+1][d]-path[k][d]));
    const steps=Math.ceil(1.2*Math.max(length(a),length(b))/spacing);
    for(let f=0;f<steps;f++) {
      const t=(k+(f+.5)/steps)/n;
      const first=trace(a,t),second=trace(b,t);
      const width=Math.hypot(...first.map((v,i)=>second[i]-v));
      const across=Math.max(1,Math.ceil(width*1.15/spacing));
      for(let i=0;i<=across;i++) {
        const u=i/across, arch=Math.sin(u*Math.PI);
        const [x,y,z]=first.map((v,d)=>mix(v,second[d],u));
        j.dot([x,y+billow*arch*Math.sin(t*Math.PI),z+arch*.194*t**5],
          norm(.52*Math.cos(u*Math.PI),-1,.27*Math.cos(t*Math.PI)),
          spacing*1.006,col(u,t));
      }
    }
  }
}

const addAntler = (j, s, sc, b, sp) => {
  const [bx, by, bz] = b;
  const beam = [
    [bx, by, bz, 0.082 * sc, 0.078 * sc],
    [bx + s * 0.16 * sc, by + 0.12 * sc, bz + 0.34 * sc, 0.068 * sc, 0.064 * sc],
    [bx + s * 0.34 * sc, by + 0.32 * sc, bz + 0.68 * sc, 0.054 * sc, 0.05 * sc],
    [bx + s * 0.44 * sc, by + 0.52 * sc, bz + 0.96 * sc, 0.036 * sc, 0.034 * sc],
    [bx + s * 0.36 * sc, by + 0.64 * sc, bz + 1.12 * sc, 0.016 * sc, 0.016 * sc]
  ];
  sw(j, beam, antlerCol, sp, [0, 1, 0]);
  sw(j, [
    [bx + s * 0.14 * sc, by + 0.1 * sc, bz + 0.3 * sc, 0.044 * sc, 0.042 * sc],
    [bx + s * 0.06 * sc, by - 0.12 * sc, bz + 0.52 * sc, 0.03 * sc, 0.028 * sc],
    [bx + s * 0.1 * sc, by - 0.2 * sc, bz + 0.68 * sc, 0.014 * sc, 0.014 * sc]
  ], antlerCol, sp, [1, 0, 0]);
  sw(j, [
    [bx + s * 0.3 * sc, by + 0.28 * sc, bz + 0.6 * sc, 0.042 * sc, 0.04 * sc],
    [bx + s * 0.54 * sc, by + 0.34 * sc, bz + 0.78 * sc, 0.028 * sc, 0.026 * sc],
    [bx + s * 0.62 * sc, by + 0.44 * sc, bz + 0.96 * sc, 0.014 * sc, 0.014 * sc]
  ], antlerCol, sp, [0, 1, 0]);
  if (sc > 0.75) {
    sw(j, [
      [bx + s * 0.42 * sc, by + 0.48 * sc, bz + 0.88 * sc, 0.032 * sc, 0.03 * sc],
      [bx + s * 0.28 * sc, by + 0.44 * sc, bz + 1.06 * sc, 0.02 * sc, 0.02 * sc],
      [bx + s * 0.24 * sc, by + 0.38 * sc, bz + 1.18 * sc, 0.012 * sc, 0.012 * sc]
    ], antlerCol, sp, [0, 1, 0]);
  }
  bead(j, [bx, by, bz + 0.02], 0.078 * sc, 'e4c686');
};

function addLimb(j,upper,fore,elbowTuft,wrist,fingers,gap) {
  const [wx,wy,wz]=wrist,s=Math.sign(wx),standing=wz<0;
  const [ex,ey,ez]=upper.at(-1);
  const cub = standing ? [
    [-.041,0,.059,.221,.246],[.121,.02,.018,.273,.276],[.224,-.084,-.133,.234,.216],
    [.205,-.213,-.267,.163,.151],[.191,-.334,-.302,.158,.124],
  ] : [
    [-.072,.056,.043,.171,.186],[.113,-.024,-.049,.146,.146],[.146,-.167,-.132,.122,.129],
    [.127,-.301,-.172,.112,.109],[.096,-.383,-.18,.109,.095],
  ];
  const adult = [...upper,...fore.slice(1)].map(([x,y,z,w,d],i)=>
    [x,y,z,w*(i>2?1.25:1.139),d*(i>2?1.25:1.139)]);
  const skin=(p,t,u,n)=>hue('157263','77daad',.517+.26*n[2]+.142*Math.sin(t*17)-.11*n[1]);
  lock(j,mirror(cub,s),(p,t,u,n)=>t>.795&&t<.876?hue('a54b0c','ffe78e',.45+.29*n[2]-.24*n[1]):skin(p,t,u,n),gap*.74,adult);
  const [tx,ty,tz]=cub[2];
  for(let k=0;k<2;k++) {
    const [x,y,z]=elbowTuft[k];
    lock(j,mirror([[tx,ty,tz,.043],[tx+.084,ty+.046,tz+.02,.049],[tx+.122,ty+.081,tz+.078,.002]],s),
      (p,t)=>hue('1e725e','f4b44f',t),.042,[[ex,ey,ez,.106],[ex+x*.53,ey+y*.55,ez+z*.52,.079],[ex+x,ey+y,ez+z,.005]]);
  }
  const [x,y,z]=cub[4];
  const palm=mirror([[x,y,z+.02,.108,.073],[x,y-.086,z,.146,.084],[x,y-.184,z-.027,.094,.057],[x,y-.213,z-.061,.009,.006]],s);
  lock(j,palm,skin,.041,[[wx,wy,wz,.117,.101],[wx,wy-.072,wz+.014,.174,.122],
    [wx,wy-.148,wz+.017,.111,.089],[wx,wy-.192,wz-.014,.015,.01]],[0,0,1]);
  fingers.forEach(([fx,fy,fz,cx,cy,cz],i)=>{
    const xx=wx+fx*1.395,yy=wy+fy*1.31,zz=wz+fz*1.453;
    const u=[-.102,0,.102,.088][i],v=i===3?.054:-.186+.31*Math.abs(u);
    lock(j,mirror([[x+u*.61,y-.048,z,.058],[x+u,y+v*.71,z-.023,.054],[x+u,y+v,z-.037,.038]],s),
      skin,.037,[[wx,wy,wz,.089],[wx+fx*.826,wy+fy*.81-.061,wz+fz*.887+.037,.066],[xx,yy,zz,.046]],[0,0,1]);
    lock(j,mirror([[x+u,y+v,z-.037,.041],[x+u*1.09,y+v-.042,z-.06,.036],[x+u*1.16,y+v-.1,z-.096,.002]],s),
      clawCol,.035,[[xx,yy,zz,.051],[xx+cx*1.31,yy+cy*1.37,zz+cz*.664+.044,.044],[xx+cx*1.726,yy+cy*1.741,zz+cz*1.95,.006]],[0,0,1]);
  });
}

// Both ages have the same spine, tail and sockets. The saddle, ribcage
// and neck follow the same correspondence as the addressable skin.
const hatchling = [
  [0,.047,.051,.016,.011],[0,.053,.173,.411,.367],[0,.055,.433,.534,.515],
  [0,.051,.646,.562,.536],[0,.017,.838,.536,.513],[0,.004,.985,.488,.454],
  [0,-.023,1.122,.408,.409],[0,-.057,1.267,.368,.355],[0,-.086,1.411,.346,.331],
  [0,-.152,1.546,.303,.291],[0,-.315,1.762,.258,.242],
];
const thunder = [
  [1.763,.438,.863,.347,.361],[1.029,.243,1.181,.391,.413],[.582,.057,1.735,.44,.471],
  [.669,.129,2.347,.455,.449],[.899,.243,2.898,.431,.445],[.738,.187,3.482,.48,.495],
  [.398,.114,4.026,.551,.57],[.352,.242,4.472,.471,.463],[.486,.468,4.962,.392,.421],
  [.383,.415,5.401,.358,.361],[.051,.048,5.699,.331,.314],
];

function riverScale(rows) {
  return (p,t,u,n) => {
    const front=Math.min(u,1-u);
    const row=t*rows;
    if(front < .087+.012*Math.sin(Math.PI*t)) {
      const rib=Math.sin(tau*(row+front*.957));
      return hue('bb7628','fff0b5',.86-.372*((1-rib)*.5)**5+.124*n[2]);
    }
    const scale=u*16+Math.floor(row)*.5;
    const fold=Math.cos(tau*scale);
    const rim=Math.cos(tau*row+.86*fold);
    const side=hue('1f896b','50c9a1',.648+.189*rim+.235*n[2]);
    if(front<.111)return hue('7ac9a1','34bd96',(front-.092)*43);
    if(front<.124)return '0f624d';
    if(front>.444&&rim>.582)return hue('236556','44a48b',fold);
    return hue(side,'0a3539',.226+front*.71-.11*fold-.17*rim);
  };
}

function spine(scene,body) {
  mesh(body,columns(hatchling),strand(thunder,[0,1,0]),.046,riverScale(16));
  const blade=(path,t,span)=>{
    const x=lerpP(path,t,0),z=lerpP(path,t,2),y=lerpP(path,t,1)+lerpP(path,t,4)*.656;
    return [[x,y,z,span*.31,span*.162],[x,y+span*.421,z+.42*span,span*.25,span*.14],
      [x,y+span*.85,z+.672*span,span*.127,span*.061],[x,y+span,z+span*.939,.007,.004]];
  };
  for(let i=1;i<20;i++){
    const t=i/21,h=.812+.266*Math.sin(i*.618);
    lock(body,blade(hatchling,t,.284*h),(p,t)=>t>.662?hue('e54529','ff9950',t):hue('104342','8ce7af',t),.046,blade(thunder,t,.672*h),[1,0,0]);
  }
  // Tapered gilt shoulder plates catch the sun as the wings rise.
  for(const s of signs)for(let i=0;i<3;i++) {
    const fan=mirror([[.204,-.081,1.124-i*.049,.059],[.369,.019,1.181-i*.066,.066],[.493,.106,1.223-i*.074,.008]],s);
    const x=.351+s*.352,z=4.209-.143*i;
    lock(body,fan,(p,t,u,n)=>hue('bc5523','ffda71',.381+.378*t+.39*n[2]),.043,
      [[x,-.048,z,.116],[x+s*.237,.107,z+.089,.123],[x+s*(.532+i*.072),.26,z+.218-i*.043,.003]]);
  }
  const root=socket(scene,body,'tail',[.272,.327,.392],thunder[0]);
  const tail=sculpt(scene,'tail_ribbon',root);
  const short=[[0,0,0,.227],[.218,.163,-.031,.211],[.532,.222,-.074,.189],[.831,.193,-.04,.158],
    [1.015,.155,.029,.109],[1.142,.075,.179,.074],[1.236,.032,.292,.048]];
  const long=[[0,0,0,.359],[.816,.31,-.121,.314],[1.529,.509,.431,.287],[1.662,.551,1.342,.214],
    [1.252,.309,2.077,.163],[1.409,.089,2.645,.134],[2.031,-.234,2.978,.085]];
  lock(tail,short,riverScale(14),.059,long);
  for(let k=-2;k<=2;k++){
    const end=(p,l)=>{
      const [x,y,z]=p.at(-1),a=l*(1.19-.128*Math.abs(k));
      return [[x,y,z,.11*l,.064*l],[x+.297*a,y+k*.084*l,z+(.194+.176*k)*l,.172*l,.075*l],
        [x+.631*a,y+k*.156*l,z+(.23+.289*k)*l,.121*l,.057*l],
        [x+.885*a,y+k*.173*l,z+(.106+.352*k)*l,.004,.003]];
    };
    lock(tail,end(short,.427),(p,t)=>hue('ea4c29','ffe5a8',1.15-t*t),.048,end(long,1));
  }
  tail.animate(56,q=>trs(undefined,1,6.42*Math.sin(tau*q+.68),norm(.19,.757,.482)));
}

function socket(scene,body,key,cub,adult,scale=1,scaleTo=1) {
  const node=sculpt(scene,key,body);
  node.dot([0,0,0],[0,0,1],.026,jade);
  node.evolve(growth.map(([input,w])=>[input,cub.slice(0,3).map((v,i)=>mix(v,adult[i],w)),mix(scale,scaleTo,w)]));
  return node;
}
function gaze(scene,head) {
  const eyes=sculpt(scene,'eyes',head);
  for (const s of signs) {
    for(let i=-16;i<=16;i++)for(let j=-16;j<=16;j++){
      const x=i/16,z=j/16,d=x*x+z*z;
      if(d>1.01)continue;
      const at=[s*(.338+.152*x),-.582+.078*x+.063*d,.039+.169*z+.013*x];
      const slit=x*(.373+.627*Math.abs(x));
      const to=[s*(.453+.197*slit),-.602+.157*slit+.054*d,.123+.12*z+.059*slit];
      let col=ink;
      if(d<.79&&z<.72){
        const pupil=Math.hypot((x+.052)*1.323,z-.07);
        col=pupil<.768?hue('1c1335','45376f',-z):hue('a84921','ffdf48',.748-z*.57);
        if(Math.hypot(x-.338*s,z-.392)<.264||Math.hypot(x+.31*s,z+.389)<.122)col='fffbea';
      }
      eyes.put(at,norm(.423*s,-1,.23*z),.016,col,to,norm(.632*s,-1,.144*z),.016);
    }
  }
  eyes.animate(96,q=>{
    const blink=Math.max(0,1-Math.min(Math.abs(q-.29167),Math.abs(q-.67708))/.016);
    return trs(undefined,[1,1,1-.889*blink]);
  });
}

function dragonHead(scene,body) {
  const socketHead=socket(scene,body,'head',[0,-.359,1.824],[.046,-.104,5.712],1,1.122);
  const head=sculpt(scene,'mask',socketHead);
  head.animate(56,q=>trs([0,0,.037*Math.sin(q*tau*3-.641)],1,10+7.36*Math.sin(q*tau),
    norm(-.442,-.103,.88)));
  measured(head,[
    [0,-.11,-.478,.015,.012],[0,-.105,-.407,.382,.356],[0,-.026,-.25,.618,.511],
    [0,0,-.042,.664,.592],[0,.039,.222,.619,.574],[0,.073,.451,.435,.43],[0,.073,.549,.012,.015],
  ],[
    [0,-.106,-.413,.015,.012],[0,-.121,-.352,.314,.367],[0,-.019,-.21,.524,.517],
    [0,-.011,.049,.634,.582],[0,.085,.283,.57,.558],[0,.164,.459,.447,.468],[0,.153,.574,.012,.011],
  ],.038,([x,y,z],t,u,n)=>{
    if(Math.hypot((Math.abs(x)-.421)/.137,(z+.166)/.073)<1&&y<-.25) return 'ff9977';
    return hue('137358','81e0b6',.52+.367*n[2]-.32*n[1]);
  });
  const upper=[
    [0,-.24,-.047,.357,.225],[0,-.428,-.109,.372,.225],[0,-.597,-.119,.283,.176],
    [0,-.712,-.106,.236,.147],[0,-.779,-.124,.132,.078],[0,-.806,-.129,.021,.01],
  ];
  const long=[
    [0,-.19,.014,.437,.344],[0,-.478,-.022,.377,.274],[0,-.795,-.047,.313,.211],
    [0,-1.074,.014,.378,.23],[0,-1.263,-.019,.288,.164],[0,-1.366,-.052,.031,.018],
  ];
  lock(head,upper,(p,t,u,n)=>hue('299776','9ae6bd',.357+.6*n[2]+.21*t),.035,long,[0,0,1]);
  lock(head,[[0,-.529,.132,.022],[0,-.525,.237,.081],[0,-.414,.379,.043],[0,-.29,.481,.009]],
    (p,t)=>hue('fce287','fff0cc',t),.029,
    [[0,-.638,.161,.018],[0,-.519,.288,.129],[0,-.357,.442,.105],[0,-.214,.599,.012]]);
  gaze(scene,head);
  for(const s of signs) {
    const pair=(a,b,c,g=.035,axis)=>lock(head,mirror(a,s),c,g,mirror(b,s),axis);
    pair([[.087,-.802,-.096,.009],[.102,-.762,-.049,.031],[.115,-.72,-.022,.013]],
      [[.129,-1.33,-.029,.017],[.157,-1.292,.067,.051],[.223,-1.23,.106,.018]],'105240',.019);
    pair([[.167,-.56,.293,.007],[.237,-.529,.32,.027],[.321,-.474,.327,.023],[.416,-.399,.3,.003]],
      [[.161,-.593,.264,.028],[.338,-.575,.335,.063],[.59,-.416,.384,.081],[.854,-.118,.553,.004]],
      (p,t)=>hue('155b59','38a989',t),.03);
    pair([[.393,-.073,.155,.072],[.599,.058,.253,.121],[.744,.182,.354,.069],[.793,.256,.473,.002]],
      [[.399,.075,.134,.148],[.617,.272,.391,.199],[.877,.496,.533,.113],[1.147,.813,.804,.006]],
      (p,t)=>hue('237e69','6adba7',t),.038);
    pair([[.441,-.053,-.077,.091],[.639,-.037,-.106,.11],[.746,.128,-.085,.072],[.782,.249,-.027,.002]],
      [[.379,-.061,-.087,.102],[.669,.063,-.207,.167],[.895,.354,-.258,.126],[1.117,.678,-.168,.004]],
      (p,t)=>hue('154a4b','5bcca0',t),.038);
    pair([[.256,.029,.259,.051],[.381,.061,.333,.042],[.414,.115,.377,.002]],
      [[.265,.012,.253,.167],[.437,.251,.526,.132],[.731,.519,.801,.003]],
      (p,t)=>hue('bb4d2d','ffc65a',t),.043);
    pair([[.171,-.627,-.232,.003],[.193,-.632,-.245,.008],[.213,-.647,-.272,.002]],
      [[.277,-.874,-.096,.037],[.259,-.939,-.213,.054],[.226,-.931,-.398,.004]],
      'fff2cf',.027);
    pair([[.316,.201,-.053,.053],[.409,.295,-.046,.046],[.569,.52,-.057,.006]],
      [[.343,.114,-.076,.093],[.678,.269,-.236,.12],[1.18,.624,-.536,.004]],
      (p,t)=>hue('a31e1a','ffb449',t),.04);
    const horn=socket(scene,head,side(s)+'_horn',[s*.262,.125,.409],[s*.22,.178,.397],.597,1.153);
    addAntler(horn,s,1,[0,0,0],.037);
    const whiskRoot=socket(scene,head,side(s)+'_whisker',[s*.203,-.635,-.114],[s*.242,-1.121,-.029],.351,1);
    const whisk=sculpt(scene,side(s)+'_whisker_tip',whiskRoot);
    whisk.animate(48,q=>trs(undefined,1,9.5*s*Math.sin(2*tau*q+.57*s),norm(.24*s,.43,.93)));
    sw(whisk,mirror([[0,0,0,.054],[.378,-.126,-.177,.046],[.764,-.067,-.208,.033],
      [1.211,.021,-.012,.031],[1.612,.188,.052,.027],[1.932,.329,-.198,.011]],s),
      (p,t)=>hue('4cd3a2','fcbd4c',t),.035,[0,0,1]);
  }
  const mane=sculpt(scene,'crown',head,[0,.36,.091]);
  mane.evolve([[0,undefined,.64],[.24,undefined,.51],[.456,undefined,.853],[.692,undefined,1.1],[1]]);
  for (let i=-4;i<=4;i++) {
    const p=i/4,crest=1-Math.abs(p);
    const u=Math.sign(p)*Math.sin(Math.abs(p)*1.437);
    lock(mane,[[u*.31,.013,.242*crest,.122,.116],[u*.588,.157,.184+.258*crest,.173,.111],
      [u*.887,.535,.135+.427*crest,.168,.073],[u*1.164,.986,-.084+.815*crest,.005,.004]],
      (p,t,u,n)=>hue('b62218','ffc442',.093+.773*t+.134*n[2]),.049,null,[1,0,0]);
  }
  const jaw=sculpt(scene,'jaw',head,[0,-.169,-.207]);
  jaw.animate(48,q=>trs(undefined,1,4.1+3.44*Math.sin(tau*3*q+.72),[1,0,0]));
  lock(jaw,[[0,.031,.014,.227,.134],[0,-.264,-.013,.298,.107],[0,-.479,-.068,.185,.068],[0,-.556,-.044,.009,.014]],
    (p,t,u,n)=>n[2]>.56?'5f1824':hue('e7a641','ffdfa7',t),.034,
    [[0,.054,.021,.314,.171],[0,-.55,-.031,.326,.133],[0,-.919,-.016,.272,.09],[0,-1.108,-.022,.017,.011]],[0,0,1]);
  for(let i=-1;i<=1;i++) {
    lock(jaw,[[i*.092,-.286,-.036,.013],[i*.102,-.339,-.086,.021],[i*.12,-.343,-.118,.003]],
      (p,t)=>hue('f65c32','ffd475',t),.037,
      [[i*.122,-.687,-.069,.089],[i*.247,-.69,-.444,.097],[i*.321,-.323,-.794+Math.abs(i)*.232,.003]]);
  }
}
export function yinglong(scene,pet) {
  const root=sculpt(scene,'',{key:'shore'},pet.at,'yinglong');
  root.dot([0,0,0],[0,0,1],.003,jade);
  root.evolve([[0,undefined,1,pet.yaw],[.217,undefined,[1.054,1.029,.874],pet.yaw+5],
    [.334,[0,0,.257],1,pet.yaw-11],[.45,[.169,.037,.573],1,pet.yaw-17],
    [.531,[.235,.042,.732],1,pet.yaw-8],[.65,[.073,.013,.575],1.021,pet.yaw+8],
    [.815,[0,0,.083],1,pet.yaw+3],[1,undefined,1,pet.yaw]]);
  const hopping=juvenileJump(scene,root,[[0,0],[.156,0],[.18,-.052],[.207,.351],[.234,.561],
    [.25,.588],[.273,.441],[.29,.593],[.302,.621],[.32,.489],[.35,.039],[.361,-.046],[.379,.045],[.414,0],[1,0]]);
  const body=sculpt(scene,'spine',hopping);
  body.animate(80,q=>trs([0,0,.029*Math.sin(q*tau*2)],1,2.315*Math.sin(q*tau),[0,0,1]));
  spine(scene,body);
  dragonHead(scene,body);
  const limb=(key,cub,adult)=>sculpt(scene,key,socket(scene,body,key+'_joint',cub,adult));
  const buildWing = (inK,outK,s) => {
    const base=socket(scene,body,side(s)+'_wing_root',[s*.298,.194,1.107],[.353+s*.378,.264,4.063],.309,1);
    const beat=sculpt(scene,side(s)+'_initial_beat',base);
    beat.dot([0,0,0],[0,0,1],.03,jade);
    beat.evolve([[0,undefined,1,11*s,[0,1,0]],[.19,undefined,.91,19*s,[0,1,0]],
      [.35,undefined,1,-26*s,[0,1,0]],[.495,undefined,1.01,16*s,[0,1,0]],
      [.65,undefined,1.04,-16*s,[0,1,0]],[.818,undefined,1,9*s,[0,1,0]],[1]]);
    const wIn = sculpt(scene,inK,beat);
    const flap=t=>{
      const pulse=Math.max(0,Math.min(1,1.68-15.7*Math.abs(t-.246)));
      return 11.5*Math.sin(t*tau*3-.3)+pulse*22.4*Math.sin((t-.163)*tau*13);
    };
    wIn.animate(160,t=>trs(undefined,1,-s*flap(t),norm(.15*s,.98,-.12*s)));
    const arm = [
      [0, 0, 0, 0.16, 0.15],
      [s * 0.72, 0.22, 0.2, 0.14, 0.13],
      [s * 1.38, 0.32, 0.72, 0.12, 0.11],
      [s * 1.75, 0.38, 1.08, 0.12, 0.11]
    ];
    const inTr = [
      [-s * 0.14, 0.16, -0.94],
      [s * 0.5, 0.3, -0.82],
      [s * 1.12, 0.42, -0.56],
      [s * 1.66, 0.46, -0.18]
    ];
    sw(wIn, arm, jadeCol, 0.078, [0, 1, 0]);
    addWingBay(wIn, arm, inTr, wingMemCol, .056, .106);
    for (let k = 0; k < 5; k++) {
      const u = 0.12 + k * 0.2;
      const px = lerpP(arm, u, 0), py = lerpP(arm, u, 1), pz = lerpP(arm, u, 2);
      sw(wIn, [
        [px, py - 0.06, pz + 0.05, 0.11, 0.044],
        [px + s * 0.34, py + 0.04, pz - 0.22, 0.14, 0.036],
        [px + s * 0.58, py + 0.16, pz - 0.58, 0.024, 0.016]
      ], maneCol, 0.068, [0, 1, 0]);
    }
    const wOut = sculpt(scene,outK,wIn, [s * 1.75, 0.38, 1.08]);
    wOut.animate(160,t=>trs(undefined,1,-s*.807*flap(t-.013),norm(.15*s,.98,-.12*s)));
    const L = s < 0 ? 1.03 : 0.95;
    sw(wOut, [
      [0, 0, 0.04, 0.065, 0.06],
      [s * 0.1, -0.12, 0.36, 0.042, 0.04],
      [s * 0.24, -0.18, 0.52, 0.014, 0.014]
    ], antlerCol, 0.048, [0, 1, 0]);
    const f1 = [[0, 0, 0, 0.09, 0.08], [s * 0.72 * L, 0.12, 0.52, 0.072, 0.064], [s * 1.52 * L, 0.28, 0.84, 0.056, 0.05], [s * 2.12 * L, 0.42, 0.92, 0.04, 0.036], [s * 2.42 * L, 0.5, 0.84, 0.022, 0.02]];
    const f2 = [[0, 0, 0, 0.078, 0.07], [s * 0.66 * L, 0.16, 0.2, 0.06, 0.054], [s * 1.38 * L, 0.32, 0.28, 0.046, 0.042], [s * 1.94 * L, 0.45, 0.16, 0.034, 0.03], [s * 2.22 * L, 0.52, -0.04, 0.02, 0.018]];
    const f3 = [[0, 0, 0, 0.07, 0.064], [s * 0.54 * L, 0.16, -0.22, 0.054, 0.048], [s * 1.12 * L, 0.3, -0.46, 0.042, 0.038], [s * 1.58 * L, 0.42, -0.78, 0.03, 0.028], [s * 1.8 * L, 0.48, -1.08, 0.018, 0.018]];
    const f4 = [[0, 0, 0, 0.066, 0.06], [s * 0.26 * L, 0.14, -0.52, 0.05, 0.046], [s * 0.52 * L, 0.24, -0.96, 0.038, 0.034], [s * 0.72 * L, 0.32, -1.38, 0.028, 0.026], [s * 0.8 * L, 0.36, -1.68, 0.018, 0.016]];
    const br = [[0, 0, 0], [-s * 0.02, 0.02, -0.32], [-s * 0.05, 0.04, -0.66], [-s * 0.07, 0.06, -0.98], [-s * 0.09, 0.08, -1.26]];
    for (const fp of [f1, f2, f3, f4]) sw(wOut, fp, antlerCol, 0.064, [0, 1, 0]);
    const wm = wingMemCol;
    addWingBay(wOut, f1, f2, wm, .06, 0.14);
    addWingBay(wOut, f2, f3, wm, .06, 0.15);
    addWingBay(wOut, f3, f4, wm, .06, 0.14);
    addWingBay(wOut, f4, br, wm, .06, 0.1);
  };
  buildWing('left_wing','left_wing_tip',-1);
  buildWing('right_wing','right_wing_tip',1);

  const aArmL = limb('left_fore',[-.322,-.222,.97],[-.062,-.116,3.813]);
  aArmL.animate(80, t => trs([0, 0, 0], 1, 4.5 * Math.sin(t * tau + 0.4), norm(0.8, 0.3, 0.5)));
  addLimb(aArmL,
    [[0.06, 0.08, 0.04, 0.22, 0.21], [-0.36, -0.2, -0.04, 0.17, 0.16], [-0.7, -0.46, -0.1, 0.15, 0.15]],
    [[-0.7, -0.46, -0.1, 0.14, 0.14], [-0.84, -0.68, 0.16, 0.11, 0.11], [-0.92, -0.86, 0.42, 0.095, 0.095]],
    [[-0.42, 0.26, -0.26], [-0.28, 0.38, -0.1]],
    [-0.92, -0.86, 0.42],
    [[-0.14, -0.2, 0.16, -0.06, -0.06, 0.12], [-0.24, -0.16, 0.22, -0.06, 0.02, 0.12], [-0.26, -0.06, 0.12, -0.04, 0.08, 0.1], [0.06, -0.22, 0.14, -0.08, -0.02, 0.1]],
    0.065);

  const aArmR = limb('right_fore',[.322,-.222,.97],[.914,-.137,3.727]);
  aArmR.animate(80, t => trs([0, 0, 0], 1, -4.5 * Math.sin(t * tau + 0.8), norm(0.8, -0.3, 0.5)));
  addLimb(aArmR,
    [[-0.06, 0.08, 0.04, 0.22, 0.21], [0.38, -0.16, -0.08, 0.17, 0.16], [0.72, -0.38, -0.2, 0.15, 0.15]],
    [[0.72, -0.38, -0.2, 0.14, 0.14], [0.92, -0.62, -0.04, 0.11, 0.11], [1.04, -0.84, 0.14, 0.095, 0.095]],
    [[0.42, 0.28, -0.24], [0.28, 0.4, -0.08]],
    [1.04, -0.84, 0.14],
    [[0.26, -0.18, 0.12, 0.08, -0.08, -0.08], [0.24, -0.24, -0.02, 0.06, -0.1, -0.1], [0.1, -0.28, -0.12, 0.02, -0.08, -0.12], [-0.08, -0.22, 0.08, -0.04, -0.08, -0.06]],
    0.065);

  const aHlegL = limb('left_hind',[-.266,.064,.449],[.203,.073,1.683]);
  aHlegL.animate(80, t => trs([0, 0, 0], 1, 4.5 * Math.sin(t * tau - 0.6), norm(0.92, 0.3, 0.25)));
  addLimb(aHlegL,
    [[0.12, 0.08, 0.04, 0.25, 0.24], [-0.28, -0.12, -0.08, 0.19, 0.18], [-0.6, -0.36, -0.24, 0.15, 0.15]],
    [[-0.6, -0.36, -0.24, 0.14, 0.14], [-0.76, -0.52, -0.62, 0.11, 0.11], [-0.96, -0.76, -0.92, 0.095, 0.095]],
    [[-0.36, 0.36, 0.12], [-0.24, 0.44, -0.06]],
    [-0.96, -0.76, -0.92],
    [[-0.24, -0.2, -0.08, -0.08, -0.08, -0.1], [-0.12, -0.28, -0.12, -0.04, -0.08, -0.12], [0.06, -0.26, -0.12, 0.02, -0.08, -0.12], [-0.18, 0.1, -0.14, -0.06, 0.04, -0.1]],
    0.068);

  const aHlegR = limb('right_hind',[.266,.064,.449],[.909,.28,1.419]);
  aHlegR.animate(80, t => trs([0, 0, 0], 1, -4.5 * Math.sin(t * tau - 0.6), norm(0.92, -0.3, 0.25)));
  addLimb(aHlegR,
    [[-0.1, 0.08, 0.04, 0.24, 0.23], [0.32, -0.14, 0.02, 0.18, 0.18], [0.64, -0.38, -0.08, 0.15, 0.15]],
    [[0.64, -0.38, -0.08, 0.14, 0.14], [0.82, -0.62, -0.36, 0.11, 0.11], [0.76, -0.88, -0.62, 0.095, 0.095]],
    [[0.36, 0.36, 0.14], [0.24, 0.44, -0.04]],
    [0.76, -0.88, -0.62],
    [[0.22, -0.22, -0.08, 0.08, -0.08, -0.1], [0.08, -0.28, -0.12, 0.02, -0.08, -0.12], [-0.1, -0.26, -0.1, -0.04, -0.08, -0.12], [0.18, 0.08, -0.14, 0.06, 0.04, -0.1]],
    0.068);

  const cradle=socket(scene,body,'cradle',[-.596,-.675,1.18],[-.985,-1.022,4.751],.017,1);
  const aPearl=sculpt(scene,'a_pearl',cradle);
  aPearl.animate(80, t => {
    const a = t * tau;
    return trs([0, 0, 0.14 * Math.sin(a + 1.2)], 1, 16 * Math.sin(a), norm(0.15, 0.15, 0.98));
  });
  bead(aPearl, [0, 0, 0], 0.22, 'fff0c2', 0.96);
  loft(aPearl, [
    [-0.18, 0.14, 0.14],
    [0, 0.27, 0.27],
    [0.18, 0.14, 0.14]
  ], ([x, y, z], t, c) => tint(Math.abs(z) < 0.05 ? 'ffbc24' : 'c8f2de', 1.12), 0.045);
  for (let i = 0; i < 3; i++) {
    const base = (i / 3) * tau, pts = [];
    for (let k = 0; k < 6; k++) {
      const f = k / 5, ang = base + f * 3.1, rad = 0.32 + 0.16 * Math.sin(f * Math.PI);
      pts.push([Math.cos(ang) * rad, Math.sin(ang) * rad * 0.72, -0.22 + f * 0.52, 0.036 * (1 - 0.55 * f), 0.02 * (1 - 0.45 * f)]);
    }
    sw(aPearl, pts, ([x, y, z], t) => tint(t > 0.5 ? 'ee563c' : 'ffbc24', 1.1), 0.042, [0, 0, 1]);
  }
  for (let i = 0; i < 6; i++) {
    const ang = (i / 6) * tau;
    aPearl.dot([Math.cos(ang) * 0.48, -0.18, Math.sin(ang) * 0.46], [0, -1, 0], 0.04, i % 2 ? 'fff8e4' : '9ee4c8');
  }
}
