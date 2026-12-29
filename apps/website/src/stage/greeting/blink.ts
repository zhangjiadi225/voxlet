import { canvas } from '../parts';
import { ease, mix } from '../../story/curves';

// Model the two edges separately. On the way down the upper lash
// flattens, then the lower lid rises to meet it. The inner corner stays put.
const steps=12, cheekSteps=5;
export const blink=(ms:number)=>ease(-88,-10,ms)*(1-ease(12,150,ms));
export function lidFrame(amount:number,smile:number){
  const shut=Math.round(amount*steps);
  const lifted=Math.round(smile*cheekSteps);
  return shut?shut-1:lifted?steps+lifted-1:-1;
}
export function lids(side:number){
  return Array.from({length:steps+cheekSteps},(_,i)=>canvas(110,100,c=>{
    const t=(i+1)/steps;
    // Coordinates run from the temple to the nose on both eyes.
    c.translate(55,49);
    c.rotate(side?.21:.13);
    if(side)c.scale(-.94,1);
    // A smile lifts the lower lid slightly while keeping both catchlights.
    if(i>=steps){
      const lift=(i-steps+1)/cheekSteps;
      const shade=c.createLinearGradient(0,26,0,43);
      shade.addColorStop(0,side?'#ffb47f':'#ffae7e');
      shade.addColorStop(.62,side?'#fdaa77':'#fea676');
      shade.addColorStop(1,'rgba(255,143,104,0)');
      c.fillStyle=shade;
      c.beginPath();
      c.moveTo(-35,20);
      const bend=53-10*lift;
      c.quadraticCurveTo(-2,bend,38,20);
      c.bezierCurveTo(25,49,-29,49,-35,20);
      c.fill();
      c.beginPath();
      c.moveTo(-35,20);
      c.quadraticCurveTo(-2,bend,38,20);
      c.strokeStyle='rgba(184,78,58,.48)';
      c.lineWidth=1.35*lift;
      c.stroke();
      return;
    }
    const outer=mix(-4,11,t),inner=mix(-13,7,t);
    const bend=mix(-47,33,t);
    const skin=c.createLinearGradient(12,-31,-9,37);
    skin.addColorStop(0,side?'#fcb383':'#fdae7e');
    skin.addColorStop(.62,side?'#fdb283':'#fdae7e');
    skin.addColorStop(1,side?'#fba475':'#fb9e74');
    c.fillStyle=skin;
    c.beginPath();
    c.moveTo(-47,outer);
    c.lineTo(-48,-15);
    c.quadraticCurveTo(-34,-45,-9,-45);
    c.quadraticCurveTo(28,-49,43,-18);
    c.lineTo(43,inner);
    c.quadraticCurveTo(0,bend,-40,outer);
    c.fill();
    const lower=ease(.54,1,t);
    if(lower){
      c.beginPath();
      c.moveTo(-40,outer);
      c.quadraticCurveTo(0,mix(76,bend-3,lower),43,inner);
      c.bezierCurveTo(42,25,26,39,5,39);
      c.bezierCurveTo(-26,38,-38,24,-40,outer);
      c.fill();
    }

    const thick=mix(10,4.5,t);
    c.fillStyle='#431b18';
    c.beginPath();
    c.moveTo(-39,outer+3);
    c.quadraticCurveTo(-2,bend+thick,42,inner);
    c.quadraticCurveTo(0,bend-thick-3,-39,outer-3);
    c.quadraticCurveTo(-45,outer,-51,outer-4);
    c.quadraticCurveTo(-47,outer+4,-39,outer+3);
    c.fill();
    c.beginPath();
    c.moveTo(-36,outer-1);
    c.quadraticCurveTo(-43,outer-4,-44,outer-12);
    c.quadraticCurveTo(-40,outer-5,-31,outer-5);
    c.fill();
  }));
}
