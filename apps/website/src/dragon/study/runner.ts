import { blend } from '../atlas';
import { running } from './run';
import type { KeyPose, Outline } from './volume';

// The stride illustration supplies the side view. Each limb has a complete
// upper and lower section, including a painted overlap under the next joint.
// Both legs use the same shoe and rest lengths, even when one is behind.
const leg:Outline[]=[
  ['trouser','body',1154,503,-49,32,
    'M1112 498 Q1115 467 1158 469 L1217 501 Q1254 509 1271 530 L1289 552 C1263 541 1191 604 1209 632 Q1185 629 1182 612 L1121 553 Q1100 532 1112 498Z'],
  ['lining','trouser',1244,576,2,8,
    'M1202 630 Q1190 598 1227 567 Q1265 532 1288 551 Q1298 573 1266 603 Q1225 644 1202 630Z'],
  ['leg','trouser',1244,576,-28,18,
    'M1220 580 Q1225 544 1255 556 L1266 573 Q1271 611 1317 679 L1314 705 L1289 715 L1260 657 Q1231 620 1220 580Z'],
  ['boot','leg',1303,702,-65,18,
    'M1262 688 Q1267 654 1306 648 L1317 664 Q1335 657 1336 674 L1318 680 L1344 690 Q1366 661 1391 686 Q1404 704 1376 720 Q1339 746 1305 760 L1287 735 L1286 713Z'],
];
const rear:Outline[]=leg.map(([id,parent,x,y,depth,r,path])=>[
  id+'_far',parent==='body'?parent:parent+'_far',x,y,depth+110,r,path,
]);

const upper:Outline[]=[
  ['body',null,1167,503,-4,38,
    'M1112 431 Q1114 397 1155 369 L1192 347 L1254 397 L1237 506 L1213 535 L1156 541 L1097 513Z'],
  ['seat','body',1167,507,16,34,
    'M1108 476 Q1158 456 1223 501 L1228 548 L1182 570 Q1111 559 1108 518Z'],
  ['strap','body',1248,417,-62,5,
    'M1241 406 L1249 417 L1156 502 L1149 488Z'],
  ['bag','body',1154,486,-84,21,
    'M1088 447 L1168 480 L1132 547 Q1111 554 1061 515 Q1059 505 1088 447Z'],
  ['sleeve','body',1152,405,-105,29,
    'M1182 382 Q1167 359 1132 372 L1069 400 Q1032 426 1060 455 Q1077 472 1110 452 L1169 428 Q1190 416 1182 382Z'],
  ['cuff','sleeve',1078,426,-113,24,
    'M1077 388 Q1048 383 1043 412 L1025 426 L1038 459 Q1090 484 1103 441 L1101 409Z'],
  ['hand','cuff',1041,441,-142,14,
    'M1043 427 L1053 445 L1042 468 L1032 471 L1012 473 L995 464 L996 445 L1007 434Z'],
  ['handle','hand',1018,459,-133,4,
    'M981 500 Q990 443 1024 455 Q1043 455 1028 517 L1023 512 Q1037 462 1022 460 Q994 454 987 503Z'],
  ['wick','handle',988,552,-141,28,
    'M984 490 L1001 487 L1019 494 L1024 506 L1033 530 L1021 578 L1005 588 L992 594 L987 602 L971 598 L967 588 L956 581 L946 566 L957 516 L965 505 L978 498Z'],
  ['sleeve_far','body',1225,404,50,24,
    'M1192 389 Q1216 364 1248 392 L1291 431 Q1327 474 1297 485 Q1257 495 1210 448Z'],
  ['cuff_far','sleeve_far',1278,456,41,23,
    'M1252 442 Q1277 403 1300 407 L1325 410 L1334 438 L1328 462 Q1306 489 1271 483 Q1243 476 1252 442Z'],
  ['hand_far','cuff_far',1316,425,20,16,
    'M1304 408 Q1306 384 1317 387 Q1327 369 1344 393 L1351 410 L1331 425 L1318 430Z'],
];

const tail:Outline[]=[
  ['tail','body',1123,498,132,19,'M1140 466 Q1048 502 982 477 Q964 478 963 506 Q1032 536 1140 522Z'],
  ['tail_curve','tail',985,497,134,22,
    'M998 487 Q991 480 968 474 L960 463 L948 452 L954 470 L930 455 Q926 437 910 428 L914 444 Q893 422 869 422 L880 434 L854 438 L852 463 L918 499 L975 515 Q1000 518 998 487Z'],
  ['tail_tip','tail_curve',871,448,136,12,
    'M880 435 Q860 425 839 429 L851 435 Q826 433 814 443 L829 445 Q767 474 782 524 L792 536 Q782 515 794 498 Q823 461 873 469 L887 465Z'],
];
const retained=new Set(['head','ear','horn','horn_far','locks','fringe','collar','plait_far','bow_far',
  'bow_near','plait_near','scarf','scarf_tip','ribbon','stream']);
const bootLine=running.loose.find(([name])=>name==='boot')![1];
const clamp=(x:number,a:number,b:number)=>Math.max(a,Math.min(b,x));
export const runner:KeyPose={
  name:'runner',origin:[1167,806],unit:11.5,
  parts:[...upper,...tail,...leg,...rear,...running.parts.filter(([id])=>retained.has(id))],
  loose:[...running.loose.filter(([id])=>retained.has(id)),['boot',bootLine],['boot_far',bootLine]],
  paint(id,art,x,y) {
    const rgb=art.at(x,y);
    const wool=()=>art.at(477+(x%17)-9,572+y%112);
    const navy=()=>art.at(386+x%14,372+y%28);
    if(id==='tail'||(id==='tail_curve'&&(x>961||y>506))){
      // Extend the scales hidden behind the glass lamp to the tail root.
      const k=clamp((y-(495+9*Math.sin((x-971)*.019)))/21,-1,1);
      const u=920+27*Math.cos((x-964)*.051);
      return art.at(u,473+.57*(u-920)+k*16);
    }
    if(id==='tail_tip'&&x>=874&&y>=460)return art.at(x,Math.min(y,463));
    if(id==='lining'||id==='lining_far')return y+(.72*(x-1222))>631?0x382433:0x1e1626;
    if(id==='seat')return wool();
    if(id==='body'){
      if(y>492+(x-1200)*.32)return wool();
      if(x<1183&&y<445 || x<1157&&y>442)return navy();
    }
    if(id==='sleeve_far'&&x<1254)return navy();
    if(id==='bag'&&y<460+(x-1103)*.37)return art.at(x,466+Math.max(0,(x-1103)*.37));
    if(id==='sleeve'&&x<1096)return navy();
    if(id==='cuff'&&x<1043&&y>431)return art.at(1057,425+(y%19));
    if(id==='trouser'||id==='trouser_far'){
      let cloth=rgb;
      if(x<1167&&y<546-(x-1131)*1.51 || y<491+(x-1175)*.32 || x<1138)cloth=wool();
      if(y>584-(x-1224)*.76&&x>1210)cloth=0x20172d;
      return id==='trouser'?cloth:blend(cloth,0x17132e,.31);
    }
    if(id==='leg'||id==='leg_far'){
      const t=clamp(x-1243-.47*(y-576),-19,19);
      const height=608+((y+8)%26);
      const u=1254+.54*(height-608);
      const rim=clamp((t-14)*.21,0,.83);
      const c=blend(art.at(u+.51*t,height),art.at(u+16.5,height),rim);
      return id==='leg'?c:blend(c,0x121027,.3);
    }
    if(id==='boot_far')return blend(rgb,0x21102e,.24);
    if(id==='scarf'||id==='stream'||id==='ribbon'){
      const r=rgb>>16,g=rgb>>8&255,b=rgb&255;
      if(x>906&&y>270&&(g>r*.55||b>r*.75))return art.at(485+x%23,333+y%14);
    }
    return rgb;
  },
};
