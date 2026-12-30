import { tau, trs } from '../../surface.mjs';
import { lock, measured, sculpt, signs } from '../mesh.mjs';

// A very small gold and jade butterfly leads the cub's glance and paw.
// It lifts away with the leap and disappears into the forming crown.
export function moth(scene,root) {
  const path=sculpt(scene,'visitor',root);
  path.evolve([[0],[.227],[.372,[.089,-.432,1.116],.587],[.475,[0,-1.34,2.735],.014],
    [.69,[0,-1.723,3.34],.014],[1,[0,-1.723,3.34],.014]]);
  path.dot([0,-.221,2.024],[0,0,1],.002,'f7f8d7');
  const moth=sculpt(scene,'moth',path);
  lock(moth,[[0,0,-.101,.007],[0,0,-.036,.027],[0,0,.06,.033],[0,-.014,.109,.009]],'722614',.025);
  for(const s of signs) {
    const wing=sculpt(scene,s>0?'moth_right':'moth_left',moth);
    const tips=(rows,c)=>measured(wing,rows.map(([x,z,w])=>[x*s,0,z,w,.019]),null,.029,c);
    tips([[.098,-.134,.005],[.094,-.094,.074],[.067,-.064,.069],[.042,.008,.026]],'00e9c9');
    tips([[.046,-.055,.013],[.088,.005,.087],[.134,.093,.101],[.194,.166,.059],[.221,.228,.001]],
      (p,t)=>t>.84?'bb360b':t>.69?'fff9cb':'ffb128');
    wing.animate(144,q=>trs(undefined,1,s*(24+54*Math.sin(39*tau*q)),[0,0,1]));
  }
  moth.animate(64,q=>{
    const focus=Math.exp(-(((q-.515625)/.092)**2));
    return trs([1.062+.371*Math.sin(q*tau*2)-.964*focus,-1.157+.329*Math.cos(q*tau),1.699+.557*Math.sin(q*tau)-.98*focus],
      .743+.065*Math.sin(q*tau*3),-18+27*Math.sin(q*tau*4),[0,1,0]);
  });
}
