import { canvas, cut, type Cast } from '../parts';
import { ease, mix, type Point } from '../../story/curves';
import { lids } from './blink';
import { mouth, smileTiles } from './smile';

export const greetingSection = '窗边女孩';

const leftEye='M457 358 Q483 326 520 338 Q549 347 544 384 Q535 414 501 412 Q465 407 457 358';
const rightEye='M618 384 Q638 349 669 359 Q692 366 701 393 Q689 429 653 431 Q611 433 618 384';
const arm='M374 543 Q352 541 332 559 L284 609 Q257 615 245 631 L215 662 Q160 754 188 807 Q215 835 328 775 L394 732 Q444 656 374 539';
const head='M160 0 H845 V402 L840 498 L734 621 L680 590 L627 565 L594 553 L591 522 Q558 543 494 502 L492 529 L472 554 L375 537 Q335 550 286 606 Q254 611 233 585 L212 558 L249 430 L214 395 L199 330Z';
const hornLeft='M379 59 L383 0 L494 2 L499 64 Q544 102 549 162 Q533 180 500 177 Q504 107 451 101 Q382 88 379 59';
const hornRight='M654 8 H796 L792 190 L737 231 L696 197 Q751 165 709 134 L661 108Z';
const restArm='M562 867 Q578 796 673 785 L699 777 L729 677 L857 676 V875 H562Z';
const ear='M305 337 Q354 324 426 349 L424 389 L397 433 L374 446 Q397 401 335 406 Q361 362 305 337Z';
const cuff='M107 564 L121 563 L113 601 Q145 625 183 594 L185 562 L213 574 Q218 602 242 627 C265 712 238 802 200 817 C74 841 0 658 79 604 L92 571Z';

// The eyebrows are separate cels. Leave the fringe and the hairline
// end of each brow on the head so the moving inner tips tuck under them.
const brows=[
  'M495 302 Q511 288 528 294 Q543 295 550 308 Q524 301 495 305Z',
  'M632 319 C644 302 667 307 683 325 L681 331 Q657 314 632 319Z',
];
export const gazeRadius=3;
export const gazeSpan=gazeRadius*2+1;
function eyes(image:HTMLImageElement,side:number){
  const x=side?608:448,y=side?347:324;
  const path=side?rightEye:leftEye;
  const [cx,cy]=side?[642,400]:[510,381];
  return Array.from({length:gazeSpan**2},(_,i)=>canvas(100,95,c=>{
    c.translate(-x,-y);
    const pupil=new Path2D();
    pupil.ellipse(cx,cy,25,30,.17,0,Math.PI*2);
    c.clip(new Path2D(path));
    c.drawImage(image,0,0);
    c.save();
    c.clip(pupil);
    const white=c.createLinearGradient(cx,cy-30,cx,cy+20);
    white.addColorStop(0,'#b07a69');
    white.addColorStop(.47,'#ffe0d1');
    white.addColorStop(1,'#fff1dc');
    c.fillStyle=white;
    c.fillRect(cx-29,cy-32,58,64);
    c.restore();
    const dx=(i%gazeSpan/gazeRadius-1)*5,dy=(Math.floor(i/gazeSpan)/gazeRadius-1)*3;
    c.translate(dx,dy);
    c.clip(pupil);
    c.drawImage(image,0,0);
  }));
}

// The back and palm meet edge-on at the same wrist. Keep their local
// pivots fixed while the projected width narrows during pronation.
const edgeWidth=.34;
export const rollFrames=9;
export const breadth=(t:number)=>mix(edgeWidth,1,t);
function wristAngles(tile:HTMLCanvasElement,x:number,wrist:number){
  const {width,height}=tile;
  return Array.from({length:rollFrames+1},(_,i)=>i===0?tile:canvas(width,height,c=>{
    // The knuckles foreshorten, while the round wrist still fills the sleeve.
    const profile=breadth(1-i/rollFrames);
    for(let y=0;y<height;y++){
      const k=mix(profile,1,ease(wrist-106,wrist-12,y));
      c.drawImage(tile,0,y,width,1,x*(1-k),y,width*k,1);
    }
  }));
}

export const fingers:[string,string,Point,string][]=[
  ['pinky','小指',[95,480],'M102 469 L57 443 Q15 433 34 469 L97 498Z'],
  ['ring','无名指',[113,453],'M127 447 L78 397 Q52 373 47 405 L96 469Z'],
  ['middle','中指',[138,438],'M151 432 L110 361 Q79 337 82 379 L118 449Z'],
  ['index','食指',[163,438],'M180 438 L170 360 Q151 326 139 360 L149 444Z'],
  ['thumb','拇指',[194,481],'M168 472 L216 412 Q254 398 241 434 L209 508 L186 521Z'],
];

export function portrait(cast:Cast,image:HTMLImageElement){
  cast.section=greetingSection;
  const tail=cut(cut(image,[1160,0,614,886]),[0,0,614,886],'M303 413L290 428L267 473L275 502L231 513L212 580L196 694H0V415L220 418Z');
  cast.add('window_tail','窗后龙尾',canvas(312,290,c=>{
    c.translate(312,-410);
    c.scale(-1,1);
    c.drawImage(tail,0,0);
  }),[18,53]);
  const torso=cut(image,[240,477,608,389],
    'M326 566 Q347 522 380 499 L464 488 L484 477 L585 477 L619 511 Q665 536 696 583 L849 736 L849 868 L238 868 L268 771 L355 638Z');
  // Restore the neck under the moving chin from the collar side of the drawing.
  const c=torso.getContext('2d')!;
  const neck=c.createLinearGradient(295,12,282,66);
  neck.addColorStop(0,'#8f4330');
  neck.addColorStop(.6,'#b85b3b');
  neck.addColorStop(1,'#d47b50');
  c.fillStyle=neck;
  c.fill(new Path2D('M254 1 L349 1 L345 51 Q330 69 303 60 L254 36Z'));
  c.save();
  c.translate(-240,-477);
  // The loose lock belongs to the head. Continue the neighbouring hair
  // and strap underneath it so a tilt never leaves a second curl behind.
  c.save();
  c.clip(new Path2D('M411 477 Q413 502 442 515 Q478 579 422 585 L420 594 Q465 598 471 552 L485 566 Q489 522 443 477Z'));
  c.globalCompositeOperation='source-atop';
  c.drawImage(image,364,477,38,60,410,477,77,60);
  c.drawImage(image,439,590,31,42,416,537,69,62);
  c.beginPath();
  c.moveTo(437,535);
  c.quadraticCurveTo(461,549,471,585);
  c.lineTo(493,585);
  c.lineTo(493,515);
  c.closePath();
  c.clip();
  c.drawImage(image,490,544,42,52,437,515,55,70);
  c.restore();
  c.globalCompositeOperation='destination-out';
  c.fill(new Path2D(restArm));
  c.restore();
  cast.add('girl','躯干与背带裙',torso,[322,369]);
  cast.add('rest_arm','搭在窗台的左手臂',cut(image,[554,663,300,221],restArm),[198,68]);
  const face=cut(image,[176,0,670,634],head);
  const skin=face.getContext('2d')!;
  skin.translate(-176,0);
  for(const [path,color] of [[leftEye,'#ffae7e'],[rightEye,'#ffba86'],[mouth,'#ffb580'],[ear,'#68505a']]){
    skin.fillStyle=color;skin.fill(new Path2D(path));
  }
  // Cover only the original brow ink, not the upper eyelids below it.
  skin.fillStyle='#ffb585';
  skin.fill(new Path2D(brows[1]));
  skin.fillStyle='#f4a679';
  skin.fill(new Path2D(brows[0]));
  skin.save();
  skin.globalCompositeOperation='destination-out';
  for(const p of [hornLeft,hornRight])skin.fill(new Path2D(p));
  skin.restore();
  cast.add('face','头部与龙角',face,[368,505]);
  cast.add('horn_left','近侧龙角',cut(image,[375,0,179,182],hornLeft),[144,155]);
  cast.add('horn_right','远侧龙角',cut(image,[648,0,155,235],hornRight),[64,198]);
  cast.add('ear','左耳鳍',cut(image,[300,320,136,131],ear),[118,51]);
  cast.add('lock','鬓发',cut(image,[397,347,92,264],
    'M435 350 C424 462 408 473 470 526 Q498 589 423 603 Q480 550 427 510 Q394 466 435 350'),[35,23]);
  cast.add('ribbon','红发带',cut(image,[250,92,249,267],
    'M259 338 Q298 276 373 233 Q319 203 361 165 L401 165 L450 112 L490 103 L488 156 L431 187 L391 241 L271 352Z'),[173,83]);
  for(const side of [0,1]){
    cast.add('eye_'+side,side?'右眼视线':'左眼视线',eyes(image,side));
    cast.add('lid_'+side,side?'右眼睑':'左眼睑',lids(side),[55,49]);
    const x=side?628:486,y=side?301:283;
    cast.add('brow_'+side,side?'右眉':'左眉',cut(image,[x,y,64,34],brows[side]),[32,18]);
  }
  cast.add('smile','嘴角与微笑',smileTiles(image),[41,25]);
  cast.add('sleeve','右上臂',cut(image,[90,531,350,300],arm),[275,80]);
  const forearm=cut(image,[36,552,232,281],cuff);
  // The hand rotates inside the opening. The underside of the cuff
  // stays behind the wrist, even when the fingers turn edge-on.
  const lining=forearm.getContext('2d')!;
  lining.globalCompositeOperation='destination-over';
  lining.clip(new Path2D('M73 22 Q112 4 150 21 V61 H73Z'));
  const shade=lining.createLinearGradient(0,16,0,59);
  shade.addColorStop(0,'#7d412c');
  shade.addColorStop(1,'#b06b43');
  lining.fillStyle=shade;
  lining.fillRect(70,12,84,51);
  cast.add('cuff','前臂与袖口',forearm,[136,198]);
  // Rotate the original resting hand around the wrist. At the sill it
  // faces inward, then turns through profile as the elbow unfolds.
  const restingHand=canvas(112,202,c=>{
    c.transform(0,1,1,0,56-819,178-729);
    c.clip(new Path2D('M561 849 Q577 810 598 803 L627 788 Q636 784 669 790 L699 794 Q717 791 732 799 Q750 814 744 839 Q741 848 724 848 L679 846 L650 860 Q631 865 635 853 Q618 867 602 858 Q590 865 578 856 Q558 860 561 849Z'));
    c.drawImage(image,0,0);
  });
  cast.add('chin_hand','搭在窗台的右手',wristAngles(restingHand,56,178),[56,178]);
  // Tuck the phalanges behind the palm as the wrist turns edge-on.
  // Each fingertip keeps a stable knuckle while it fans out.
  for(const [id,title,[x,y],path] of fingers)
    cast.add('digit_'+id,title,cut(image,[16,330,236,206],path),[x-16,y-330]);
  cast.add('wave','招呼的手掌',wristAngles(cut(image,[16,330,236,293],
    'M84 480 Q89 458 105 452 L121 437 Q133 433 143 433 L163 429 Q190 428 194 459 L211 473 L202 516 L187 540 L183 600 Q144 632 107 603 L117 540Z'),134,268),[134,268]);
  const upturned=cut(image,[859,247,210,113],
    'M866 270 L970 250 Q1050 251 1050 329 Q1041 351 1010 354 L997 326 L912 323Z');
  cast.add('offer','向上托光的手掌',Array.from({length:7},(_,i)=>i===0?upturned:canvas(210,113,c=>{
    // The thumb is hidden by the near edge of the palm during the roll.
    for(let x=0;x<210;x++){
      const k=1-.53*(i/6)*(1-ease(104,161,x));
      c.drawImage(upturned,x,0,1,113,x,(89-.35*(162-x))*(1-k),1,113*k);
    }
  })),[162,90]);
  const spark=canvas(42,42,c=>{
    c.translate(21,21);
    c.fillStyle='#ffc34c';c.fillRect(-13,-13,26,26);
    c.fillStyle='#fffbc9';c.fillRect(-10,-10,20,20);
  });
  cast.add('seed','第一颗像素',spark,[21,21]);
}
