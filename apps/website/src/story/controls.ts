import { createLight } from '../light';
import { dark, ease, hello, release, arrival, screenPoint, shots, type Frame, type Point } from './shots';
import type { Transport } from './transport';

export function byId<T extends HTMLElement = HTMLElement>(id: string) {
  return document.getElementById(id) as T;
}

// A single gesture may start one leg. Keep its inertial tail out of the drawing.
function bindGestures(transport: Transport) {
  let previous = -Infinity, distance = 0;
  const blocked = (e: Event) => e.target instanceof Element && e.target.closest('dialog');
  window.addEventListener('wheel',e=>{
    if(blocked(e)||e.ctrlKey||e.metaKey||e.altKey||Math.abs(e.deltaY)<=Math.abs(e.deltaX))return;
    e.preventDefault();
    if (e.timeStamp - previous > 185 || distance * e.deltaY < 0) distance = 0;
    previous = e.timeStamp;
    if (Math.abs(distance) >= 36) return;
    distance += e.deltaMode ? Math.sign(e.deltaY) * 40 : e.deltaY;
    if (Math.abs(distance) >= 36) transport.step(Math.sign(distance));
  },{passive:false});
  let start:number|undefined;
  window.addEventListener('touchstart',e=>{
    start=e.touches.length===1&&!blocked(e)&&!(e.target instanceof Element&&e.target.closest('#maker'))?e.touches[0].clientY:undefined;
  },{passive:true});
  window.addEventListener('touchend',e=>{
    if(start===undefined)return;
    const dy=start-e.changedTouches[0].clientY;
    if(Math.abs(dy)>42)transport.step(Math.sign(dy));
    start=undefined;
  });
}

export function createControls(transport: Transport, replay: () => void, turn: () => void, wake:()=>void) {
  bindGestures(transport);
  const stage = byId('stage');
  const enter = byId('enter');
  const dialog = byId<HTMLDialogElement>('about');
  const play = byId('play');
  const visit = byId('visit');
  const sail = byId('sail');
  const headline = document.querySelector<HTMLElement>('.headline')!;
  const closing = document.querySelector<HTMLElement>('.closing')!;
  const pixel = byId('turn-pixel');
  const narration = byId('narration');

  const chapters = shots.map(({ name, text }, i) => {
    const button = document.createElement('button');
    button.title = name;
    button.ariaLabel = name + '. ' + text;
    button.onclick = () => transport.move(i);
    byId('chapters').append(button);
    return button;
  });
  const start = () => transport.step(1);
  enter.ariaLabel = 'Play the story';
  enter.title = 'Play the story';
  enter.setAttribute('href', '#window');
  enter.onclick = e => { e.preventDefault(); start(); };
  visit.onclick = start;
  document.querySelector<HTMLAnchorElement>('.wordmark')!.onclick = e => { e.preventDefault(); replay(); };
  byId('replay').onclick = replay;
  const skipAhead=()=>transport.move(transport.ms<hello?2:5);
  byId('next').onclick=()=>transport.running?skipAhead():start();
  const light=createLight(start,wake);
  const skip=byId('skip');
  skip.onclick=skipAhead;
  const line=byId('line'),period=byId('period'),stop=byId('full-stop');
  const standIn=period.querySelector('span')!;
  closing.hidden=false;
  closing.style.visibility='hidden';
  function measure(){
    const center=(el:HTMLElement):Point=>{
      const box=el.getBoundingClientRect();
      return [box.left+box.width/2,box.top+box.height/2];
    };
    return {dot:center(period),dotSize:period.offsetWidth,punctuation:center(stop),size:stop.offsetWidth};
  }
  let metrics=measure();
  const observer=new ResizeObserver(()=>{metrics=measure();wake()});
  for(const node of [line,stop,stage])observer.observe(node);
  function prepare(f:Frame){
    f.drawing=f.ms===hello?light.art:light.drawing;
    [f.cubeX,f.cubeY]=f.finale.rise?metrics.punctuation:metrics.dot;
    f.cubeSize=f.finale.rise?Math.max(20,metrics.size)*(.52+.48*f.finale.lit):metrics.dotSize;
  }
  play.onclick = () => transport.toggle();
  pixel.onclick = turn;
  byId('about-link').onclick = e => { e.preventDefault(); dialog.showModal(); };
  dialog.onclick = event => {
    if (event.target !== dialog) return;
    const rect = dialog.getBoundingClientRect();
    if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) dialog.close();
  };
  byId('workshop').onclick = () => {
    dialog.close();
    start();
  };

  window.addEventListener('keydown', e => {
    if (dialog.open || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.target instanceof Element && e.target.closest('input,select,textarea,dialog')) return;
    if(e.repeat)return;
    if (e.code === 'Space' && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      transport.toggle();
      return;
    }
    if (e.key === 'Home') { e.preventDefault(); replay(); return; }
    const step = ['ArrowDown','ArrowRight','PageDown'].includes(e.key) ? 1 :
      ['ArrowUp','ArrowLeft','PageUp'].includes(e.key) ? -1 : 0;
    if (step) {
      e.preventDefault();
      transport.step(step);
    }
  });

  let idle = 0;
  const reveal = () => {
    document.body.classList.add('awake');
    clearTimeout(idle);
    idle = window.setTimeout(() => document.body.classList.remove('awake'), 1600);
  };
  window.addEventListener('pointermove', reveal, { passive: true });
  window.addEventListener('pointerdown', reveal, { passive: true });
  window.addEventListener('keydown', reveal);
  let current = -1;
  function display(f:Frame){
    const { position, view, shot } = f;
    const atStart = f.ms===0 && !transport.running;
    const atEnd = transport.complete;
    const holding=f.ms===hello&&!transport.running;
    document.body.classList.toggle('drawing',holding);
    const invitation=ease(hello-320,hello,f.ms)*(1-ease(hello,hello+220,f.ms));
    stage.style.setProperty('--invitation',String(invitation));
    light.panel.hidden=!invitation;
    light.panel.inert=!holding;
    skip.hidden=atStart||atEnd||holding;
    skip.ariaLabel=f.ms<hello?'Skip to drawing':'Skip to the ending';
    document.body.classList.toggle('immersed', !atStart && !atEnd && !transport.paused);
    const opening = ease(0, .35, position);
    const ending = f.finale.title;
    if (current !== shot) {
      current = shot;
      stage.dataset.scene = shots[shot].name.toLowerCase();
      narration.textContent = shots[shot].text;
      chapters.forEach((el, i) => {
        if (i === shot) el.setAttribute('aria-current', 'step');
        else el.removeAttribute('aria-current');
      });
    }
    const emphasis = opening * (1 - ending);
    stage.style.setProperty('--top-shade', String(.22 + emphasis * .46));
    stage.style.setProperty('--low-shade', String(.15 + .62 * ending + emphasis * (.43 + .17 * ease(.76, 1, position) * (1 - ease(2, 2.45, position)))));
    headline.style.opacity=String(1-opening);
    headline.inert=opening===1;
    // Remove chrome for the unbroken black and the first glimmer. Pausing
    // or tabbing into controls always restores access to the transport.
    document.body.classList.toggle('in-passage',transport.running&&f.ms>=dark-720&&f.ms<arrival);
    stage.style.setProperty('--shading',String(1-ease(release,dark-600,f.ms)+ease(arrival,arrival+630,f.ms)));
    pixel.style.visibility=shot===5?'visible':'hidden';
    closing.style.visibility=f.finale.rise?'visible':'hidden';
    if (f.finale.rise) {
      pixel.style.left=f.cubeX+'px';
      closing.style.setProperty('--title', String(ending));
      closing.style.setProperty('--links', String(f.finale.links));
      pixel.style.top = f.cubeY + 'px';
      pixel.style.setProperty('--size', f.cubeSize + 'px');
    }
    closing.inert = !atEnd;

    enter.hidden = !atStart;
    visit.hidden = !atStart || !!f.intro;
    sail.hidden=visit.hidden||!f.sail;
    if(!sail.hidden&&f.sail){
      sail.style.transform='translate('+f.sail[0]+'px,'+f.sail[1]+'px)';
    }
    if (!visit.hidden) {
      const [x, y] = screenPoint(view, [1270, 370]);
      Object.assign(visit.style, {
        left: x + 'px', top: y + 'px',
        width: view.scale * 270 + 'px',
        height: view.scale * 240 + 'px',
      });
    }
    byId('replay').hidden = !atEnd;
    byId('transport').hidden = atStart || atEnd;
    const running = transport.running;
    play.classList.toggle('playing', running);
    play.ariaLabel = running ? 'Pause story' : 'Play story';
  }
  function showPeriod(f:Frame, native:boolean){
    const visible=!!f.intro&&!native;
    period.style.visibility=visible?'visible':'hidden';
    if(!visible)return;
    const dx=f.cubeX-metrics.dot[0],dy=f.cubeY-metrics.dot[1];
    standIn.style.transform='translate('+dx+'px,'+dy+'px) scale('+f.cubeSize/metrics.dotSize+')';
    standIn.style.setProperty('--yaw',f.yaw+'rad');
  }
  return { showPeriod, prepare, display, dialog, stage, pixel, close:()=>observer.disconnect() };
}
