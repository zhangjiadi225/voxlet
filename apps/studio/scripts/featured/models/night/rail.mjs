import { rail, trainAt } from '../../../../src/registries/featured/nightport.ts';
import { plate } from '../../images.mjs';
import { tau, tint, trs } from '../surface.mjs';

const front=[0,-1,0], up=[0,0,1], down=[0,0,-1];
const clamp=v=>Math.max(0,Math.min(1,v));
const steel='283750', shade='111a2e', rim='56778d', copper='ad5b37', gold='ffb841';

// Parts share a 1774 by 887 drawing. Metalwork and interior lighting keep
// the same colour language, even at the very different scales of the train
// and the street. Filter a 2 x 2 footprint before fitting the front skin.
function pigment({width,height,data}) {
  if (width!==1774 || height!==887) throw Error('Skyrail atlas registration changed');
  return (u,v)=>{
    const i=4*((u|0)+width*(v|0));
    const j=i+4*width;
    const mix=k=>(data[i+k]+data[i+k+4]+data[j+k]+data[j+k+4]+2)>>2;
    return [mix(0),mix(1),mix(2)];
  };
}

// The open webs use strips with a cut upper flange. Backs and undersides
// remain darker so the holes still read from across the harbour.
function girder(part, a, b, width, color, edge, pitch=.22) {
  const span=b.map((v,i)=>v-a[i]);
  const length=Math.hypot(...span);
  const count=Math.ceil(length/pitch);
  const rows=Math.max(1,Math.ceil(width/pitch));
  const step=length/count;
  const rise=Math.hypot(span[0],span[2])||1;
  for(let i=0;i<count;i++) for(let j=0;j<rows;j++) {
    const h=((j+.5)/rows-.5)*width;
    const u=(i+.5)/count;
    part.dot([a[0]+u*span[0]-h*span[2]/rise,a[1]+u*span[1],a[2]+u*span[2]+h*span[0]/rise],
      front,Math.max(step,width/rows)*.93,j===rows-1&&edge?edge:color);
  }
}

// Bolted saddles, insulated conductors and a worn upper flange carry the
// wheel load into the open web. Alternate seats drain through scuppers.
function fishplates(deck) {
  const y=-2.88;
  for(let i=0;i<40;i++) {
    const x=-110+i*5.5;
    const dark=i%2===0?'19253e':'22324c';
    girder(deck,[x+.04,y,-.13],[x+5.41,y,-.13],.135,dark,undefined,.098);
    girder(deck,[x+.17,y,-3.17],[x+5.3,y,-3.17],.09,'0d1324',undefined,.158);
    girder(deck,[x+.4,y,-2.96],[x+1.78,y,-2.96],.074,'b48962',undefined,.112);
    for(let j=0;j<14;j++) {
      const edge=j%2===0?-.025:-.62;
      deck.dot([x+.16+j*.385,y-.035,edge],front,.072,j%3===0?'ffce94':'5c768b');
    }
    const plateZ=i%2?-1.13:-2.76;
    girder(deck,[x-.33,y,plateZ],[x+.33,y,plateZ],.59,'25324a','6a7883',.091);
    for (const delta of [-.198,.198]) for (const h of [-.175,.175]){
      deck.dot([x+delta,y-.047,plateZ+h],front,.085,'0a121e');
      deck.dot([x+delta-.019,y-.081,plateZ+h+.022],front,.053,'b8a183');
    }
    girder(deck,[x-1.05,y,-.49],[x+.83,y,-.49],.26,'0f1a2d',steel,.118);
    if(i%2===1) {
      for(let j=0;j<7;j++) {
        const u=x-.91+j*.245;
        girder(deck,[u,y-.06,-.53],[u+.11,y-.06,-.385],.09,'617386',undefined,.081);
      }
    } else {
      girder(deck,[x-.65,y-.074,-.51],[x+.39,y-.074,-.51],.083,'ef9128','ffdb72',.074);
    }
    // Water glints on the upper edge of the brace, rust stays in its foot.
    const left=i%2?-.85:-2.89, right=i%2?-2.89:-.85;
    girder(deck,[x+.37,y+.12,left],[x+5.13,y+.12,right],.091,'1e2b43',undefined,.113);
    for(let j=1;j<5;j++) {
      const p=j/5;
      deck.dot([x+.37+p*4.76,y+.045,left*(1-p)+right*p],front,.086,j===2?copper:'70889b');
    }
  }
}

function guideway(scene,ink) {
  const deck=scene.joint('rail_deck',undefined,[0,rail.y,rail.z]);
  const strip=(y,z,width,color,edge,pitch)=>girder(deck,[-110,y,z],[110,y,z],width,color,edge,pitch);
  // Two carrying rails with a central slot. Individual cross-ties let
  // the blue water show through even in a steep overhead shot.
  for (const side of [-1,1]) {
    const y=side*2.64;
    strip(y,-.36,.76,shade,side<0?'afcce2':rim,.19);
    strip(y,-.79,.17,steel,rim);
    strip(y,-3.07,.42,shade,side<0?rim:steel);
    strip(y-.06,-.31,.093,'244468',undefined,.13);
    for(let i=0;i<20;i++){
      const x=-110+i*11;
      const face=side<0?steel:shade;
      girder(deck,[x,y,-2.94],[x+5.5,y,-.81],.37,face,side<0?rim:steel);
      girder(deck,[x+5.5,y,-.81],[x+11,y,-2.94],.37,face,side<0?rim:steel);
      girder(deck,[x+5.5,y,-2.94],[x+5.5,y,-.81],.42,face);
      for (const dx of [0,5.5]) {
        const z=dx===0?-2.86:-1;
        girder(deck,[x+dx-.36,y-.065,z],[x+dx+.36,y-.065,z],.62,face);
        deck.dot([x+dx,y-.14,z],front,.129,side<0?copper:rim);
      }
      if (side>0) continue;
      girder(deck,[x+1.1,y-.15,-.5],[x+3.7,y-.15,-.5],.12,i%4===0?'ffd993':'62ddef',undefined,.118);
      for(let j=0;j<3;j++) {
        const at=x+8.7+j*.45;
        girder(deck,[at,y-.13,-.58],[at+.29,y-.13,-.2],.18,j===2?'ffd28a':copper,undefined,.108);
      }
    }
  }
  for(let i=0;i<100;i++) {
    const x=-109+i*2.2;
    for(let y=-2.49;y<=2.6;y+=.3) {
      deck.dot([x,y,-.27],up,.265,Math.abs(y)>2.2?rim:steel);
      deck.dot([x,y,-.51],down,.267,shade);
    }
  }
  // Pick up the flaked blue enamel of the market's steel beam on the
  // fixed track. Strand the inspection lights toward the front of it.
  for(let i=0;i<1760;i++) {
    const x=-110+(i+.5)*.125;
    const u=37+(i*2)%1680;
    for(let j=0;j<4;j++) {
      const color=ink(u,459+j*3);
      deck.dot([x,-2.74,-.255-j*.13],front,.118,color);
    }
  }
  fishplates(deck);
  // Inspection conduit, with slack between clamps on alternate spans.
  for(let x=-110;x<110;x+=.19) {
    const dip=Math.sin((x+110)*Math.PI/11);
    deck.dot([x,-.67,-2.45-.55*dip*dip],front,.172,'171c2c');
  }
}

// Source rows are registered against actual floor plates, rather than
// stretching the round lantern to match the height of the entire block.
const xOf=u=>(u-887)*84/1722;
function sourceRow(z) {
  if(z<2.25) return 546-z*71/2.25;
  if(z<3) return 475-(z-2.25)*25/.75;
  if(z<8) return 450-(z-3)*111/5;
  if(z<16.7) return 339-(z-8)*184/8.7;
  if(z<19) return 155-(z-16.7)*75/2.3;
  return 80-(z-19)*40/1.3;
}

function frontage(u,v) {
  if (v>=451) return v>=476?.28:.02;
  if (v>=422 && (v<=428 || v>=439 && v<=444)) return .10;
  if (v>=343) {
    const bay=Math.abs(((u+23)%117)-58.5);
    if(v<=378) return .68+(378-v)*.017;
    return 1.84-.55*clamp((bay-42)/9);
  }
  if (u<167 || u>1520) return .32;
  if (u>788 && u<997 && v>148) return 1.35;
  if (v>=313) return .79;
  if (v>=191) {
    if (u>=298 && u<=615) return 1.73-.95*Math.sin((u-298)*Math.PI/317);
    if (u>=1305 && u<=1521) return 1.82-.83*Math.sin((u-1305)*Math.PI/216);
    return u>1077 && u<1257?1.37:2.10;
  }
  return v<114?3.03:2.42;
}

function shopLights(scene) {
  // Only painted bright strokes are commutated. A dim backing remains on
  // the signboard and each tube steps just in front of it as it lights.
  const row=['night','fair','snout','gill','scale','fin','fork'];
  const lamps=row.map((name,i)=>{
    const tube=scene.joint('market_'+name,'market');
    tube.animate(324,q=>{
      const t=18*q;
      const pulse=i<2?(t-(i?.18:.03)+6)%6:(t-(6-i)*.122+3)%3;
      const off=i<2 ? pulse<.104 || (pulse>.217 && pulse<.356) : pulse<.46;
      return trs([0,off?.19:-.052,0]);
    });
    return tube;
  });
  return (u,v,[r,g,b])=>{
    if (u>75 && u<162 && v>180 && v<340 && r>165 && g>85 && r>b*1.2) return lamps[v>259?1:0];
    if (u>1543 && u<1712 && v>220 && v<297 && b>160 && g>95) {
      return lamps[2+Math.min(4,Math.floor((u-1543)/33))];
    }
  };
}

function lantern(scene) {
  const glow=scene.joint('port_lantern','market',[xOf(893),.035,16.96]);
  const tassel=scene.joint('port_fringe','port_lantern',[0,0,-8.71]);
  glow.animate(144,q=>trs(undefined,1,1.38*Math.sin(tau*5*q)+.37*Math.sin(tau*7*q),[0,1,0]));
  tassel.animate(180,q=>trs(undefined,1,4.38*Math.sin(tau*5*q-.84)+2.15*Math.sin(tau*11*q),[0,1,0]));
  for(let k=-4;k<=4;k++){
    const x=k*.037;
    girder(tassel,[x,0,-.06],[x*1.68,0,-1.52+.14*Math.cos(k)],.04,
      k%2?'a31619':'fa4625',undefined,.064);
  }
  girder(tassel,[-.24,-.06,-.25],[.24,-.06,-.25],.16,gold,'ffe497',.072);
  return glow;
}

// The measured eaves stop below the little antennas and lantern hooks.
// Interpolating their profile leaves a continuous roof at an oblique view.
const ridge=[
  [26,457],[39,357],[52,354],[60,192],[72,163],[73,149],[166,149],[168,133],
  [227,133],[230,183],[291,201],[293,128],[322,118],[347,121],[349,198],
  [358,198],[361,126],[406,118],[417,126],[418,198],[487,198],[488,137],
  [531,131],[597,100],[661,132],[702,137],[705,201],[762,172],[780,160],
  [837,133],[863,115],[892,109],[925,117],[982,149],[1022,161],[1024,211],
  [1073,212],[1076,127],[1112,125],[1119,189],[1123,147],[1214,143],[1218,107],
  [1319,107],[1322,157],[1400,158],[1405,193],[1434,190],[1437,125],[1492,84],
  [1548,121],[1551,215],[1711,215],[1715,313],[1726,357],[1749,456],
];

function roofRow(u) {
  const i=ridge.findIndex(([x])=>x>u);
  const [l,a]=ridge[i-1], [r,b]=ridge[i];
  return a+(b-a)*(u-l)/(r-l);
}

// Cross-sections run from the near skin towards the far rail. The cut face
// between successive terraces matters as much as the horizontal top, in
// particular along the long curved leading edge of the locomotive.
function roofCap(part,sections,pitch) {
  let prev;
  for(const section of sections) {
    const {x,z,start,end,color}=section;
    const dz=prev?z-prev.z:0;
    const wall=Math.abs(dz)>pitch*1.59;
    const slope=wall?0:dz/pitch;
    const length=Math.hypot(1,slope,.15);
    const normal=[-slope/length,-.15/length,1/length];
    for(let y=start+.07;y<end;y+=pitch) {
      // The panoramic glass continues over the centre of the cockpit.
      const band=section.glass && Math.abs(y)<.92*end;
      const paint=band?(Math.abs(y)<.23?'275074':'132940'):color;
      part.dot([x,y,z],normal,pitch*.92,y<start+.19?rim:paint);
    }
    if(wall) {
      const face=dz>0?section:prev;
      const n=dz>0?[-1,0,0]:[1,0,0];
      for(let h=Math.min(z,prev.z)+.03;h<Math.max(z,prev.z);h+=pitch) {
        for(let y=face.start+.05;y<face.end;y+=pitch)
          part.dot([(x+prev.x)*.5,y,h],n,pitch*.94,steel);
      }
    }
    prev=section;
  }
}

function marketSkin(scene,market,ink) {
  const tube=shopLights(scene);
  const glow=lantern(scene);
  const columns=861, rows=210, dx=84/columns, dz=20.3/rows;
  const roof=[];
  const skin=new Float32Array(columns*rows).fill(8);
  for(let i=0;i<columns;i++) {
    const x=-42+(i+.5)*dx, u=26+2*i;
    const eave=roofRow(u);
    let height=0;
    for(let j=0;j<rows;j++) {
      const z=(j+.5)*dz, v=sourceRow(z);
      const c=ink(u,v);
      const max=Math.max(...c);
      if ((v>475||v<eave) && max<14) continue;
      const y=frontage(u,v);
      skin[j*columns+i]=y;
      if(v>=eave) height=z;
      const lat=(v-244)/90;
      const lng=(u-893)/101;
      const radius=lat*lat+lng*lng;
      if(radius<=1.008) {
        glow.dot([x-xOf(893),1.37*(1-Math.sqrt(Math.max(0,1-radius))),z-16.96],front,.092,c);
        if (radius>.84) market.dot([x,1.72,z],front,.097,'420f11');
      } else {
        if(v>345 && v<380 && u>886 && u<899 && c[0]>c[1]*1.75) c[0]=c[1];
        const sign=tube(u,v,c);
        if(sign) sign.dot([x,y,z],front,.092,c);
        market.dot([x,y,z],front,.092,sign?tint(c,v>218&&u>1500?.5:.22):c);
      }
    }
    if(i%3===1 && height>3) roof.push({x,z:height,start:frontage(u,eave),end:7.88,
      color:i%12===1?'31506a':'202c45'});
  }
  roofCap(market,roof,.295);

  // Extrude the exposed eaves and shop-wall returns. Near-black glazing
  // and silhouettes stay opaque inside a bay. True negative spaces in the
  // truss and between chimneys remain open to the buildings behind.
  for(let j=0;j<rows;j++) for(let i=0;i<columns;i++) {
    const k=j*columns+i;
    const y=skin[k];
    if(y>=8) continue;
    const x=-42+(i+.5)*dx,z=(j+.5)*dz;
    for(const side of [-1,1]) {
      const n=side>0?[1,0,0]:[-1,0,0];
      if(j%3===1) {
        const neighbor=i+side;
        const end=neighbor<0||neighbor>=columns?7.86:skin[k+side];
        const max=Math.min(end,y+(z<2.3?.63:i>1&&i<columns-2?1.3:7.8));
        if(max>y+.32) for(let d=y+.15;d<max;d+=.318) market.dot([x,d,z],n,.279,d<y+.37?steel:shade);
      }
      if(i%3===1 && z>2.3 && z<15.4) {
        const end=skin[k+side*columns];
        for(let d=y+.15;d<Math.min(y+1.48,end-.11);d+=.318)
          market.dot([x,d,z],side>0?up:down,.284,side>0?steel:shade);
      }
    }
  }
}

// Hand-pixelled coats on the near pavement. The legs clear the sill and
// swing behind the real front railing, not over the glass of the shops.
const passenger=[
  '   aaaaa   ',
  '  abbbbba  ',
  '  accccca  ',
  '  abbbbbe  ',
  '   abbbe   ',
  '  ddddddd  ',
  ' cdaaaabd  ',
  ' babbbbad  ',
  ' babbbbad  ',
  ' babbbbad  ',
  ' aabceead  ',
  ' aabbbbba  ',
  '  accccca  ',
  '  abbbbba  ',
];

function nightOwl(scene,id,x0,x1,delay,scarf) {
  const coat=scene.joint('passer_'+id,'market',[x0,.68,3.99]);
  const palette={a:'151220',b:'242238',c:'61404a',d:scarf,e:'ffa965'};
  const unit=.087;
  passenger.forEach((row,i)=>{
    for(let j=0;j<row.length;j++) {
      const ink=palette[row[j]];
      if(ink) coat.dot([(j-5)*unit,0,(14-i)*unit],front,unit*.95,ink);
    }
  });

  function gait(q){
    const time=(18*q+delay)%18;
    const walk=clamp(((time<9?time:18-time)-.5)/8);
    const wave=14*Math.PI*walk;
    return [walk, Math.sin(wave),Math.sin(2*wave)];
  }
  coat.animate(360,q=>{
    const [walk,stride]=gait(q);
    return trs([(x1-x0)*walk,0,.076*stride*stride],1,.98*stride,[0,1,0]);
  });
  for(const side of [-1,1]) {
    const step=scene.joint(coat.key+(side===1?'_boot':'_leg'),coat.key,[0,.17*side,0]);
    girder(step,[0,0,0],[0,0,-.88],.228,side===1?'332134':'151325',undefined,.082);
    girder(step,[-.1,0,-.88],[.21,0,-.88],.161,'171221','915441',.084);
    step.animate(360,q=>{
      const [,stride,bounce]=gait(q);
      return trs([0,0,.052*side*bounce-.128*stride*stride],1,side*24*stride,[0,1,0]);
    });
    const sleeve=scene.joint(coat.key+(side===1?'_sleeve':'_arm'),coat.key,[0,.24*side,.64]);
    girder(sleeve,[0,0,0],[.07,0,-.58],.208,'332233','76443b',.079);
    sleeve.dot([.065,0,-.64],front,.118,side===1?'67382a':'df7541');
    sleeve.animate(240,q=>trs(undefined,1,-side*27*gait(q)[1],[0,1,0]));
  }
}

function marketFrame(market) {
  // Rear chords and the shadowed web carry the street, with an uninterrupted
  // open corridor underneath for the train when the deck has risen.
  for(let i=0;i<16;i++) {
    const x=-39+4.875*i,y=7.54;
    girder(market,[x,y,.39],[x+2.45,y,2.22],.28,shade,steel,.25);
    girder(market,[x+2.45,y,2.22],[x+4.875,y,.39],.28,shade,steel,.25);
    for(let d=.4;d<7.71;d+=.255) {
      market.dot([x,d,.33],down,.246,steel);
      market.dot([x,d,.10],down,.246,shade);
      market.dot([x,d,2.19],down,.246,shade);
    }
  }
  girder(market,[-39,7.55,.28],[39,7.55,.28],.48,shade,steel,.28);
  girder(market,[-42,7.55,2.41],[42,7.55,2.41],.48,shade,steel,.28);
  for(let x=-41.88;x<42;x+=.31) {
    for(let d=.20;d<7.87;d+=.31) {
      market.dot([x,d,2.26],down,.288,(Math.floor(x+42)%7===0)?steel:shade);
    }
    market.dot([x,6,1.81],front,.206,'56373a');
  }
  for(const x of [-32.8,-11.7,11.7,32.8]) {
    for(let d=.22;d<5;d+=.26) market.dot([x,d,2.07],down,.204,d<1.1?gold:'856245');
  }
}

function ventilators(scene) {
  for(const [i,u,v,r] of [[0,245,235,1.27],[1,1257,134,.734],[2,1298,134,.734]]) {
    const rotor=scene.joint('market_vent_'+i,'market',[xOf(u),i?2.30:1.98,i?17.33:12.92]);
    for(let blade=0;blade<7;blade++) {
      for(let j=1;j<12;j++) {
        const a=blade*tau/7+.027*j;
        const s=(.12+j*.057)*r;
        rotor.dot([s*Math.sin(a),0,s*Math.cos(a)],front,r*.086,j===11?'465e70':'273248');
      }
    }
    rotor.dot([0,-.06,0],front,r*.187,'797775');
    rotor.animate(288,q=>trs(undefined,1,(i===2?-1:1)*360*(7+i)*q,[0,1,0]));
  }
}

// Keep the passenger bays and numbered cabs as separate measured spans.
// Narrow the passenger bay on the end car to preserve the rake of its nose.
function trainColor(ink,car,t,z) {
  let u;
  const v=788-z*20;
  if(car===0||car===4) {
    const s=car===0?t:1-t;
    u=s<.49 ? 1108+356*s/.49 : 1464+268*(s-.49)/.51;
    if(car===4) u=1774-u;
  } else {
    u=666+t*442;
    // Distinct arrangements of the occupants, without moving the doors.
    if(v>696 && v<724 && u>=712 && u<1062) u=712+(u-712+78*(car-1))%350;
  }
  return ink(u,v);
}

function carJoint(scene,index) {
  const origin=trainAt(0,index).x;
  const car=scene.joint('car_'+index,undefined,[origin,rail.y,rail.z]);
  // Collapse all five cars independently outside the two portals. Linear
  // interpolation on the translation always preserves the 23-unit pitch.
  const end=trainAt(1,index).x;
  const edge=rail.span+.22;
  const xs=[origin,-edge,-rail.span,rail.span,edge,end];
  car.drive('train',xs.map(x=>{
    const value=(x-origin)/(end-origin);
    return [value,trs([x-origin,0,0],trainAt(value,index).scale)];
  }));
  return car;
}

function carriage(car,ink,index) {
  // Hold fine samples on the leading cab as the tracking shot closes in.
  const columns=index===0?336:index===4?260:216;
  const rows=Math.round(columns*7/22.8);
  const dx=22.8/columns, dz=7/rows;
  const roof=[];
  const interval=index===0?3:2;
  for(let i=0;i<columns;i++) {
    const t=(i+.5)/columns, x=(t-.5)*22.8;
    const nose=index===0?t:index===4?1-t:0;
    const taper=clamp((nose-.616)/.384);
    const width=2.11-1.51*taper*taper*taper-.54*clamp((nose-.968)/.032);
    const pixels=[];
    let top=0, low=rows, topY=0, bottomY=0;
    for(let j=0;j<rows;j++) {
      const z=(j+.5)*dz;
      const c=trainColor(ink,index,t,z);
      pixels.push(c);
      // Exclude the painted halo at the tip, not the dark glazing.
      if(nose>.878 && z>3.79-(nose-.878)*19.1) continue;
      if(Math.max(...c)>16) {top=j;low=Math.min(low,j);}
    }
    for(let j=low;j<=top;j++) {
      const z=(j+.5)*dz;
      const dome=clamp((z-5.24)/1.64);
      const skirt=clamp((1.34-z)/1.27);
      const window=z>3.1 && z<4.62 && nose<.59;
      const y=Math.min(-.06,-width+(window?.103:0)+.78*dome*dome+.43*skirt*skirt);
      car.dot([x,y,z],front,dx*.948,pixels[j]);
      if(j===top) topY=y;
      if(j===low) bottomY=y;
    }
    if(i%interval===1 && low<=top && width>.29) {
      roof.push({x,z:(top+.36)*dz,start:topY,end:-topY,glass:nose>.585 && nose<.857,color:nose>.57?'7995ae':i%16===1?rim:steel});
      for(let y=bottomY+.115;y<-bottomY;y+=.29)
        car.dot([x,y,(low+.5)*dz+.012],down,.244,shade);
    }
  }
  // Soften the stepped plate only along the swept windscreen. The air
  // intakes behind it retain their straight vertical end faces.
  const heights=roof.map(({z})=>z);
  for(let i=1;i<roof.length-1;i++) {
    if(index===0&&roof[i].x>1.72 || index===4&&roof[i].x<-1.72) {
      roof[i].z=(heights[i-1]+2*heights[i]+heights[i+1])/4;
    }
  }
  roofCap(car,roof,dx*interval);
  for(const sign of [-1,1]) {
    if(index===0&&sign===1 || index===4&&sign===-1) continue;
    // Bellows span the narrow gap between cars, with blue-lit metal ribs.
    for(let z=1.16;z<5.96;z+=.165) for(let y=-1.77;y<1.9;y+=.205) {
      car.dot([sign*11.47,y,z],[sign,0,0],.185,z>5.6?'506687':'142339');
    }
    girder(car,[sign*11.45,-1.76,1.15],[sign*11.45,-1.76,5.89],.22,'1c2a3e',rim,.125);
  }
  if(index===0||index===4) {
    const sign=index===0?1:-1;
    const lamp=index===0?'98edff':'fc192a';
    girder(car,[sign*8.91,-1.87,2.92],[sign*9.98,-1.64,2.72],.173,lamp,
      index===0?'ffffff':'ffc068',.068);
    car.dot([9.64*sign,-1.91,2.82],front,.149,'fff8e9');
  }
}

export function yardRig(scene) {
  const market=scene.joint('market',undefined,[0,-17,rail.z]);
  market.drive('lift',[[0,trs()],[1,trs([0,0,27])]]);
  const cars=Array.from({length:rail.cars},(_,i)=>carJoint(scene,i));
  return {market,cars};
}

export function railYard(scene) {
  const {market,cars}=yardRig(scene);
  const ink=pigment(plate('skyrail'));
  marketSkin(scene,market,ink);
  marketFrame(market);
  nightOwl(scene,0,-33,-21,.1,'ed521a');
  nightOwl(scene,1,8,-4,5.1,'3ea7cb');
  nightOwl(scene,2,22,34,12.7,'f4ac2a');
  ventilators(scene);
  guideway(scene,ink);
  cars.forEach((car,i)=>carriage(car,ink,i));
}
