import { ease, hello, screenPoint, shots, type Frame } from './shots';
import type { Transport } from './transport';

export function byId<T extends HTMLElement = HTMLElement>(id: string) {
  return document.getElementById(id) as T;
}

// One wheel gesture must not advance both sides of the greeting hold.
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
    start=e.touches.length===1&&!blocked(e)?e.touches[0].clientY:undefined;
  },{passive:true});
  window.addEventListener('touchend',e=>{
    if(start===undefined)return;
    const dy=start-e.changedTouches[0].clientY;
    if(Math.abs(dy)>42)transport.step(Math.sign(dy));
    start=undefined;
  });
}

export function createControls(transport: Transport, replay: () => void, turn: () => void) {
  bindGestures(transport);
  const stage = byId('stage');
  const enter = byId('enter');
  const dialog = byId<HTMLDialogElement>('about');
  const play = byId('play');
  const visit = byId('visit');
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
  byId('next').onclick = () => {
    if(transport.running)transport.move(transport.ms<hello?2:5);
    else start();
  };
  const outside = byId('outside');
  outside.onclick = start;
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
    if (e.code === 'Space' && !(e.target instanceof HTMLButtonElement || e.target instanceof HTMLAnchorElement)) {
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
  function display(f: Frame) {
    const { position, view, shot } = f;
    const atStart = f.ms===0 && !transport.running;
    const atEnd = transport.complete;
    const passage = position > 2 && position < 3 && !f.reduced;
    document.body.classList.toggle('in-passage', passage);
    const shade = f.road ? Math.max(1 - ease(.11, .49, f.road.gather), f.road.dawn) : 1;
    stage.style.setProperty('--shade', String(shade));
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
    headline.style.opacity = String(1 - opening);
    headline.style.transform = f.reduced ? '' : 'translateY(' + (-opening * 12) + '%)';
    closing.hidden = !f.finale.rise;
    if (!closing.hidden) {
      closing.style.setProperty('--title', String(ending));
      closing.style.setProperty('--links', String(f.finale.links));
      pixel.style.top = f.cubeY + 'px';
      pixel.style.setProperty('--size', f.cubeSize + 'px');
      pixel.style.visibility = shot === 5 ? 'visible' : 'hidden';
    }
    closing.inert = !atEnd;
    outside.hidden = transport.running || f.ms!==hello;
    visit.hidden = enter.hidden = !atStart;
    if (atStart) {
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
  return { display, dialog, stage, pixel };
}
