import {download,drawing,ink,side} from './art';
export type {Drawing} from './art';

export function createLight(send:()=>void,wake:()=>void){
  const panel=document.getElementById('maker')!;
  const grid=document.getElementById('drawing')!;
  const tools=document.getElementById('inks')!;
  const undo=document.querySelector<HTMLButtonElement>('#undo')!;
  const erase=document.querySelector<HTMLButtonElement>('#erase')!;
  const submit=document.querySelector<HTMLButtonElement>('#give')!;
  const save=document.querySelector<HTMLButtonElement>('#save')!;
  const colors=['Gold','Starlight','Coral','Sea glass'];
  const initial=drawing();
  let art=initial,pen=1,focus=40;
  let stroke:{id:number;last:number;color:number}|undefined;
  const history:number[][]=[];
  const swatches=colors.map((name,i)=>{
    const el=document.createElement('button');
    el.title=name;el.ariaLabel=name;el.style.setProperty('--ink',ink(i+1));
    el.onclick=()=>{pen=i+1;update()};
    tools.append(el);return el;
  });
  function select(i:number){
    buttons[focus].tabIndex=-1;
    buttons[i].tabIndex=0;
    focus=i;
  }
  const moves:Record<string,number>={ArrowUp:-side,ArrowDown:side,ArrowLeft:-1,ArrowRight:1};
  const buttons=art.cells.map((_,i)=>{
    const cell=document.createElement('button');
    cell.tabIndex=i===focus?0:-1;
    cell.onfocus=()=>select(i);
    cell.onclick=e=>{
      if(e.detail)return; // pointer contacts are drawn on press, not release
      history.push(art.cells);
      paint(i,i,art.cells[i]===pen?0:pen);
    };
    cell.onkeydown=e=>{
      const delta=moves[e.key];
      if(!delta)return;
      e.preventDefault();e.stopPropagation();
      const next=i+delta;
      if(Math.abs(delta)===1&&Math.floor(next/side)!==Math.floor(i/side))return;
      buttons[next]?.focus({preventScroll:true});
    };
    grid.append(cell);
    return cell;
  });
  let displayed:number[]|undefined;
  function update(notify=true){
    buttons.forEach((cell,i)=>{
      if(displayed?.[i]===art.cells[i])return;
      const k=art.cells[i];
      cell.style.backgroundColor=k?ink(k):'';
      cell.ariaLabel='Row '+(Math.floor(i/side)+1)+', column '+(i%side+1)+', '+(colors[k-1]??'empty');
      cell.setAttribute('aria-pressed',String(!!k));
    });
    displayed=art.cells;
    swatches.forEach((b,i)=>b.setAttribute('aria-pressed',String(pen===i+1)));
    undo.disabled=!history.length;
    erase.disabled=!art.points.length;
    save.hidden=!art.custom||!art.points.length;
    submit.firstElementChild!.textContent=art.points.length?'Light her lantern':'Use the star';
    if(notify)wake();
  }
  function paint(from:number,to:number,color:number){
    const copy=art.cells.slice();
    const x=from%side,y=Math.floor(from/side);
    const dx=to%side-x,dy=Math.floor(to/side)-y;
    const n=Math.max(1,Math.abs(dx),Math.abs(dy));
    for(let j=1;j<=n;j++)copy[Math.round(y+dy*j/n)*side+Math.round(x+dx*j/n)]=color;
    art=drawing(copy);update();
  }
  function cellAt(e:PointerEvent){
    const r=grid.getBoundingClientRect();
    const x=Math.floor(side*(e.clientX-r.left)/r.width),y=Math.floor(side*(e.clientY-r.top)/r.height);
    return x<0||x>=side||y<0||y>=side?-1:y*side+x;
  }
  grid.onpointerdown=e=>{
    if(!e.isPrimary||e.button!==0||stroke)return;
    const i=cellAt(e);
    if(i<0)return;
    e.preventDefault();
    grid.setPointerCapture(e.pointerId);
    select(i);
    history.push(art.cells);
    stroke={id:e.pointerId,last:i,color:art.cells[i]===pen?0:pen};
    paint(i,i,stroke.color);
  };
  grid.onpointermove=e=>{
    if(!stroke||e.pointerId!==stroke.id)return;
    const next=cellAt(e),last=stroke.last;
    stroke.last=next;
    if(next>=0&&next!==last)paint(last<0?next:last,next,stroke.color);
  };
  grid.onlostpointercapture=()=>{stroke=undefined};
  erase.onclick=()=>{
    history.push(art.cells);
    art=drawing(Array(side*side).fill(0));update();
  };
  undo.onclick=()=>{
    const previous=history.pop();
    if(previous){art=drawing(previous);update()}
  };
  panel.onkeydown=e=>{
    if((e.metaKey||e.ctrlKey)&&!e.shiftKey&&e.key.toLowerCase()==='z'){
      e.preventDefault();undo.click();
    }
  };
  save.onclick=()=>download(art);
  submit.onclick=send;
  update(false);
  return {panel,get art(){return art},get drawing(){return art.points.length?art:initial}};
}
