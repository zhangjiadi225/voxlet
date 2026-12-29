export type Point = [number, number];
export const clamp=(n:number,min=0,max=1)=>Math.min(max,Math.max(min,n));
export const mix=(a:number,b:number,t:number)=>a+(b-a)*t;
export function ease(from:number,to:number,n:number){
  const p=clamp((n-from)/(to-from));
  return p*p*(3-2*p);
}
