import { sweep, trs, tau, bead } from '../../surface.mjs';
import { carve, sides, eyes, ivory, grin, amulet, jade } from './sculpt.mjs';
import { stance, ears } from './stance.mjs';

const orange='f99742', stripe='bc4e20', fluff='fff8da';
function tabby([x,y,z],t) {
  if(z<.47||y<-.452&&Math.abs(x)<.495) return fluff;
  return y>.035&&Math.cos(y*13+z*4.1)>.54&&Math.abs(x)>.273?stripe:orange;
}
export function feifei(scene,pet) {
  const rig=stance(scene,pet,{turn:-39,lift:1.628,cadence:4,rear:-7,hat:[1.18,1.16,1.036],
    shoulder:[.386,-.561,2.29,.544,-.987],hip:[.504,.56,2.14,.551,1.29],
    neck:[0,-.58,1.723],skull:[0,-1.213,2.894]});
  const { root,head,trunk,child,grow,reveal }=rig;
  carve(trunk,[[.156,.274,-.14,.576],[.384,.688,-.55,.984],[.714,.774,-.833,1.128],
    [1.038,.656,-.817,.936],[1.341,.418,-.652,.196],[1.492,.109,-.54,-.261]],tabby,.054,
    [[1.227,.17,-1.023,-.298],[1.478,.58,-1.462,1.55],[1.843,.714,-1.603,1.836],
      [2.187,.772,-1.528,1.794],[2.534,.588,-1.55,.869],[2.833,.294,-1.53,-.418]]);
  rig.legs(tabby,fluff);
  carve(head,[[-.684,.149,-.481,-.212],[-.561,.626,-.642,.44],[-.319,.908,-.75,.671],
    [-.011,.99,-.804,.754],[.34,.907,-.681,.708],[.587,.687,-.482,.552],[.721,.067,-.104,.142]],
    ([x,y,z])=>{
      const u=Math.abs(x);
      if(z<-.198+Math.max(0,.408-u*1.8)&&y<.251) return fluff;
      if(y<-.28&&z>.19+Math.abs(u-.01)*.749&&(u<.056||Math.abs(u-.235*z-.101)<.056))return stripe;
      if(u>.658&&Math.cos(z*27+u*7.6)>.462&&y>-.627||y>.367&&Math.cos(x*17+z*2)>.59)return stripe;
      return orange;
    },.039);
  ears(rig,head,{rim:stripe,base:orange,pink:'ef8c70',width:.62,height:.712,tip:'743721'});
  eyes(rig,head,.426,-.737,.022,.234,'4698b7',.634);
  carve(head,[[-.596,.123,-.743,-.59],[-.422,.471,-.921,-.596],[-.209,.432,-.904,-.648],[-.133,.147,-.841,-.583]],fluff,.035);
  grin(head,-.943,-.201,.093);
  const collar=child('collar',trunk,[0,-.733,1.118]);
  grow(collar,trs([0,-.667,1.292],1.361));
  sweep(collar,[[-.561,.399,.019,.063],[-.317,-.077,.014,.075],[0,-.184,-.048,.076],
    [.317,-.077,.014,.075],[.561,.399,.019,.063]],'c7211a',.039,[0,0,1]);
  amulet(rig,collar,[0,-.165,-.037]);
  for(const s of sides) {
    const plume=child('tuft'+s,head,[.6*s,0,.472]);
    reveal(plume,.359,.605);
    for(let n=0;n<3;n++){
      sweep(plume,[[.25*s,.052,.383,.064],[(.435+.071*n)*s,.016,.741,.081,.04],
        [(.476+.104*n)*s,.048,.949+.13*n,.047,.038],[(.548+.137*n)*s,.216,1.413-.091*n,.007]],
        (p,t)=>t>.71?'f9ab21':'094b44',.036);
      const dots=child('cheek'+s+'_'+n,head);
      const outer=.632+n*.016;
      dots.animate(96,t=>trs([0,0,0],1,1.44*Math.sin(tau*t*5+n),[0,1,0]));
      sweep(dots,[[s*outer,-.628,-.265,.025],[s*1.057,-.692,-.174-.112*n,.019],[s*(1.439-.044*n),-.537,-.12-.228*n,.006]],'ffdb91',.024);
      sweep(plume,[[s*.027,.06,-.626,.142],[s*.318,.118,-.557-.202*n,.163],
        [s*.506,.081,-.482-.258*n,.096],[s*(.839-n*.133),.043,-.224-.45*n,.008]],
        ([x,y,z],u)=>u>.78?jade:fluff,.042);
    }
    sweep(head,[[s*.54,-.721,-.165,.006],[s*.686,-.62,-.192,.054],[s*.826,-.463,-.143,.007]],'f98375',.03);
    for(let i=0;i<2;i++){
      const start=.22+i*.017;
      sweep(plume,[[s*-.381,-.812,-.413+i*.138,.012],[s*-.164,-.804,-.274+i*.12,.046],
        [s*start,-.489,-.096+i*.204,.009]],i?'159572':'69362b',.025);
    }
    const moss=child('frond'+s,root,[s*.6,-1.037,.167]);
    reveal(moss,.688,.964);
    for(let i=0;i<5;i++){
      const h=i*.678;
      const end=[s*(.314+i*.174),.024+i*.38,.81+.321*Math.sin(h*2)];
      sweep(moss,[[0,0,0,.133,.064],[s*.411,end[1]*.599,.271,.19,.054],
        [end[0]*.814,end[1]*.849,end[2]*.662,.136,.037],[...end,.012]],
        (p,t)=>t>.77?'f9cb49':i%2?'0f9074':'72d185',.051,[1,0,0]);
    }
    bead(moss,[s*.81,.22,.433],.116,'ffc039',.32);
  }
  const curl=child('curl',trunk,[0,.884,.459]);
  bead(curl,[0,0,0],.012,orange);
  grow(curl,trs([0,.719,1.526],1.458,-2));
  const embrace=child('embrace',curl);
  bead(embrace,[0,0,0],.021,orange);
  embrace.drive('play',[[0,trs()],[.48,trs([0,-.18,.02],1,42)],[1,trs([0,-.38,-.035],[1,1,.962],64)]]);
  const tail=child('plume',embrace);
  tail.animate(104,t=>trs([0,0,0],1,12*Math.sin(t*tau*2)+4*Math.cos(tau*t*5),[0,.8,.6]));
  // A tapering plume with the tip turned towards the camera. Each lock
  // follows the bend of the brush so the reverse view has a clear silhouette.
  sweep(tail,[[0,0,0,.138],[-.502,.278,.11,.242],[-.973,.339,.456,.38],
    [-1.236,.248,1.079,.45],[-1.296,.12,1.65,.488],[-1.569,-.036,2.124,.369],
    [-1.941,-.289,2.317,.213],[-2.365,-.623,2.215,.012]],
    ([x,y,z],t)=>t<.199?orange:z<.51?'fac67f':fluff,.049);
  for (const d of [-1,1]) for (let i=0;i<3;i++){
    const a=i*.28;
    sweep(tail,[[-1.115,.121+d*.171,.604+a,.092],[-1.443,.162+d*.205,.841+a,.202],
      [-1.673,.034+d*.206,1.161+a,.118],[-1.752,-.097+d*.223,1.516+a,.008]],i%2?ivory:fluff,.054);
  }
  const stream=child('verdure',tail);
  reveal(stream,.308,.659);
  for(let i=0;i<4;i++){
    const x=-.88-i*.258;
    const y=i%2?.28:-.288;
    sweep(stream,[[-1.138,.138,.853,.113],[-1.238,.173+y,1.563,.189,.111],[x,.062+y,2.324,.211,.092],
      [x-.536,-.152+y,2.724-.055*i,.178,.072],[x-1.116,-.416+y,2.879-.139*i,.014]],
      (p,t)=>t>.759?'ffbd31':i%2?'166d46':'2abb86',.049);
  }
}
