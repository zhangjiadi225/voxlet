import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type {
  VoxletCamera, VoxletHostPacket, VoxletStageHandle,
} from '@voxlet/web';
import { BESTIARY, type Exhibit } from '../../registries/featured';
import { useActorEffects, type Effect } from './useActorEffects';
import { PARTICLE_MOTIONS } from '../../registries/particleMotions';
import { prepareStage, foxAt, foxViews, type FoxView, viewBetween } from './stage';
import { rail } from '../../registries/featured/nightport';
import { dispatch } from './direction/world';
import { exhibitionGrade } from './direction/grade';
import { disperse, groupPose, spiritAt, ageAt, transfer } from './direction/metamorphosis';
import { portrait, spiritOf, spirits } from '../../registries/featured/bestiary';
import { portAt } from './direction/port';
import { LibraryCache } from '../projects/libraryCache';
import { loadExhibit } from './sources';
import type { Source } from '../projects/sources';
import { hasWebGPU } from '../../shared/studioWasm';

const reduced = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

export function usePerformance(work: Exhibit, cache: LibraryCache) {
  const stage = useRef<VoxletStageHandle>(null);
  const { asset } = work;
  const book = work.spirit==='lake';
  const spirit=spiritOf(work.spirit ?? '');
  const [source, setSource] = useState<Source>();
  const [error, setError] = useState('');
  const [loaded, setLoaded] = useState('');
  const [paused, setPaused] = useState(reduced);
  const [showing, setShowing] = useState(false);
  const [night, setNight] = useState(work.id === 'isometric');
  const [position, setPosition] = useState(0);
  const [pulse, setPulse] = useState(1);
  const [selected, setSelected] = useState('');
  const [adults, setAdults] = useState<Set<string>>(new Set());
  const [departing, setDeparting] = useState(false);
  const [follow, setFollow] = useState<number>();
  const [detail, setDetail] = useState(false);
  const suspended = useRef(paused);
  suspended.current = paused;
  const [fast, setFast] = useState(false);
  const camera = useRef<VoxletCamera | undefined>(undefined);
  const actor = useRef('');
  const duration = useRef(0);
  const opening = useRef(false);
  const [take, setTake] = useState(0);
  const channels = useRef(new Map<string, { frame: number; value: number }>());
  const ready = loaded === asset.id && !error;
  const id = work.id;
  const effects = useActorEffects(stage, actor, ready, setPaused, id === 'particle');
  const send = (command: VoxletHostPacket) => stage.current?.sendPacket(command);
  const effectCommand = (command: Parameters<VoxletStageHandle['sendEffectCommand']>[0]) => {
    try { stage.current?.sendEffectCommand(command); }
    catch (error) { setError(String(error)); }
  };

  useEffect(() => {
    if (!hasWebGPU()) return;
    const request = new AbortController();
    loadExhibit(cache, asset, request.signal).then(result => {
      if (!request.signal.aborted) setSource(result);
    }).catch(reason => { if (!request.signal.aborted) setError(String(reason)); });
    return () => request.abort();
  }, [asset, cache]);

  useEffect(() => {
    const running = channels.current;
    return () => running.forEach(channel => cancelAnimationFrame(channel.frame));
  }, []);

  // Camera and day/night edits still work on a paused frame. Evolution
  // and train time pause together with the actors, also in a hidden tab.
  function ease(channel: string, end: number, ms: number, apply: (v: number) => void,
    { timed=false, delay=0, initial=0 }={}) {
    const state = channels.current.get(channel) ?? { frame: 0, value: initial };
    cancelAnimationFrame(state.frame);
    const start = state.value;
    const origin = timed ? stage.current?.getPlaybackTelemetry()?.sceneTimeMs : undefined;
    let last=performance.now(), elapsed=-delay;
    const draw = (now: number) => {
      if (reduced()) elapsed=ms;
      else if (origin !== undefined) {
        // Sample the same clock as the native transfer, including pauses,
        // scaled time, and mid-flight changes of playback speed.
        const sceneTime = stage.current?.getPlaybackTelemetry()?.sceneTimeMs;
        if (sceneTime !== undefined) elapsed = sceneTime - origin - delay;
      } else if (!timed || (!suspended.current && !document.hidden)) elapsed+=Math.max(0,Math.min(80,now-last));
      last=now;
      const t = Math.min(1, Math.max(0,elapsed/ms));
      state.value = start + (end - start) * (timed ? t : t*t*(3-2*t));
      if (elapsed>=0) apply(state.value);
      if (channels.current.get(channel) !== state) return;
      if (t<1) state.frame=requestAnimationFrame(draw);
      else if (channel==='view') channels.current.delete(channel);
    };
    channels.current.set(channel, state);
    draw(last);
  }

  function parameter(name: string, value: number) {
    send({ cmd: 'setAgentParam', actor_id: actor.current, name, value });
  }

  function portLight(value: number) {
    effectCommand({ op: 'grade', grade: exhibitionGrade(id, { daylight: 1 - value }) });
    send({cmd:'setAgentParam',actor_id:'sunset',name:'day',value:1-value});
    send({cmd:'setActorParticles',actor_id:'koi',motion:'scan',progress:value});
    send({cmd:'setNightBlend',value:.72*value});
    stage.current?.getCanvasElement()?.closest<HTMLElement>('.pg-work')?.style.setProperty('--daylight', String(1-value));
  }

  function clip(clip_id: string, time_ms = 0) {
    send({ cmd: 'seekActorTimeMs', actor_id: actor.current, clip_id, time_ms: Math.round(time_ms) });
  }

  function changeShape(value: number) {
    if (opening.current) {
      opening.current = false;
      clip('flight');
    }
    setPulse(value);
    parameter('pulse', value);
  }

  // Both cancellation and the natural end of a held eclipse release the
  // non-looping wing track. A replay has already selected its own opening.
  const wasLunar = useRef(false);
  useEffect(() => {
    if (wasLunar.current && !effects.effect && !showing && !opening.current) clip('flight');
    wasLunar.current = id === 'particle' && effects.effect === 'eclipse';
  }, [id, effects.effect, showing]);

  function playMotion(name: Effect) {
    if (id === 'particle') {
      changeShape(1);
      clip(name === 'eclipse' ? 'lunar' : 'flight');
    }
    effects.play(name);
  }

  function holdEffect(value: number) {
    if (id === 'particle' && effects.effect === 'eclipse') clip('lunar', value * PARTICLE_MOTIONS.eclipse.ms);
    effects.hold(value);
  }

  function shot(ms: number) {
    if (camera.current) send({ cmd: 'setCamera', ...camera.current });
    seek(ms / duration.current);
  }

  function seek(value: number) {
    setPaused(true);
    setPosition(value);
    send({ cmd: 'seekTimeline', group: 'inspection', time_ms: Math.round(value * (duration.current - 1)) });
  }

  function start(initial: boolean) {
    const still = initial && paused;
    if (!initial) {
      setPaused(false);
      setTake(n => n + 1);
      if (camera.current) send({ cmd: 'setCamera', ...camera.current });
    }
    setPosition(0);
    if (!initial) effects.stop();
    if (id === 'particle') {
      opening.current = !initial;
      send({ cmd: 'clearAgentParam', name: 'pulse', actor_id: actor.current });
      if (initial) { clip('flight'); changeShape(1); }
      else { setPulse(0); clip('idle'); }
    } else if (id === 'qingqiu') {
      stopChannels();
      setSelected('');
      if (!initial && stage.current) {
        if(book) {
          effectCommand({ op: 'clear' });
          for(const s of spirits)groupPose(stage.current,s,0);
          setAdults(new Set());
        } else {
          disperse(stage.current,'cub',spirit.motion,0);
          disperse(stage.current,'guardian','scan',0);
        }
      }
      // Both ages and the water share one scene clock.
      send({ cmd: 'seekTimeMs', time_ms: 0 });
    } else if (id === 'anime' || id === 'isometric') {
      clip('idle');
      if (!initial) {
        stopChannels();
        if (id === 'anime') send({ cmd: 'resetActorTransform', actor_id: actor.current });
        if (id === 'isometric') {
          send({cmd:'seekTimeMs',time_ms:0});
          dispatch(stage.current!, actor.current, 0);
          portLight(1);
          setNight(true);
          setDeparting(false);
          setDetail(false);
          setFollow(undefined);
        }
      }
    } else if (id === 'hibit-3d') {
      send({ cmd: 'seekTimeline', group: 'inspection', time_ms: still ? 15570 : 0 });
    } else {
      send({ cmd: 'seekTimeMs', time_ms: 0 });
    }
  }

  function applyStyle() {
    send({ cmd: 'setRenderStyle', transparent_bg: !asset.isMacroScene, sprite_lighting: 0,
      parallax_strength: asset.hasParallax ? 0.35 : 0, dof_strength: 0 });
  }

  const close = detail || !!selected;
  useLayoutEffect(() => {
    if (!ready || showing || (id === 'particle' && effects.effect === 'eclipse')) return;
    const engine = stage.current!;
    const canvas = engine.getCanvasElement();
    if (!canvas) return;
    const apply = () => effectCommand({ op: 'grade', grade: exhibitionGrade(id, {
      effect: effects.effect || undefined, close,
      pixelRatio: canvas.width && canvas.clientWidth ? canvas.width / canvas.clientWidth : 1,
      daylight: 1 - (channels.current.get('light')?.value ?? 1),
    }) });
    apply();
    if (id !== 'particle' && !effects.effect) return;
    const observer = new ResizeObserver(apply);
    observer.observe(canvas);
    return () => observer.disconnect();
  }, [ready, showing, id, take, close, effects.effect, asset.id]);

  function onLoad(bytes: Uint8Array) {
    if (source?.bytes !== bytes || source.id !== asset.id) return;
    if (!stage.current?.getInspectionMeta()) return setError('Missing scene metadata');
    const setup = prepareStage(stage.current, id);
    actor.current = setup.actor;
    camera.current = setup.camera;
    duration.current = setup.clips.find(c => c.id === 'idle')?.durationMs ?? 0;
    applyStyle();
    start(true);
    setLoaded(asset.id);
  }

  useEffect(() => {
    if (showing || !ready || !['particle', 'hibit-3d'].includes(id)) return;
    const timer = window.setInterval(() => {
      const player = stage.current;
      if (!player) return;
      const sample = player.getPlaybackTelemetry();
      if (!sample) return;
      if (id === 'hibit-3d') {
        setPosition(sample.progress);
      } else if (opening.current) {
        const t = sample.clipClockMs;
        if (id === 'particle') {
          const pose = player.getActorPose(actor.current);
          const shape = pose.ok && pose.resolvedParams?.find(param => param.id === 'pulse');
          if (shape) setPulse(shape.value);
          if (t >= 3120) changeShape(1);
        }
      }
      if (!opening.current && id !== 'hibit-3d') clearInterval(timer);
    }, 40);
    return () => clearInterval(timer);
  }, [ready, id, take, showing]);

  function act(clip: string) {
    setPaused(false);
    send({ cmd: 'playActorSequence', actor_id: actor.current, clips: [clip, 'idle'] });
  }

  function stopChannels() {
    swap.current?.abort();
    for (const state of channels.current.values()) cancelAnimationFrame(state.frame);
    channels.current.clear();
  }

  function flyTo(target: VoxletCamera) {
    const current = stage.current?.getInspectionMeta()?.camera;
    if (!current) return;
    cancelAnimationFrame(channels.current.get('view')?.frame ?? 0);
    channels.current.delete('view');
    ease('view', 1, 680, t => send({ cmd: 'setCamera', ...viewBetween(current, target, t) }));
  }

  function releaseCamera() {
    cancelAnimationFrame(channels.current.get('view')?.frame ?? 0);
    channels.current.delete('view');
    setFollow(undefined);
  }

  const swap=useRef<AbortController|null>(null);
  useEffect(()=>()=>swap.current?.abort(),[]);
  function switchSpirit(name:string, select:(id:string)=>void) {
    const next=BESTIARY.find(w=>w.spirit===name);
    if(!next || !stage.current || next===work)return;
    // Reset the outgoing take, but keep the canvas and its GPU device alive.
    const change = () => {
      stopChannels();
      setPaused(reduced());
      setSelected('');
      setAdults(new Set());
      setLoaded('');
      setSource(undefined);
      select(name);
    };
    if (reduced() || paused || book) return change();
    swap.current?.abort();
    const controller=swap.current=new AbortController();
    // Warm the next pack while the outgoing coat is still fully readable.
    void loadExhibit(cache,next.asset,controller.signal).catch(()=>undefined).then(()=>{
      if(controller.signal.aborted)return;
      const engine=stage.current;
      if(!engine)return;
      const ages=selected==='cub'?['cub']:selected==='guardian'?['guardian']:['cub','guardian'];
      for(const key of ['cub','guardian','view']) {
        cancelAnimationFrame(channels.current.get(key)?.frame??0);
        channels.current.delete(key);
      }
      ease('switch',1,760,t=>{
        if(controller.signal.aborted)return;
        for(const age of ages)disperse(engine,age,'wind',t);
        if (t >= 1) change();
      });
    });
  }

  function frameFox(view: FoxView) {
    setSelected(view === 'meeting' ? '' : view);
    for (const age of ['cub', 'guardian'] as const) {
      const target = view !== 'meeting' && view !== age ? 1 : 0;
      if (!channels.current.has(age) && target===0) continue;
      ease(age, target, 900, v => disperse(stage.current!,age,age==='cub'?spirit.motion:'scan',v));
    }
    flyTo(view==='meeting'?foxViews.meeting:portrait(spirit,view));
  }

  function grow(pet: string, adult: boolean, delay=0) {
    const was=channels.current.get(pet)?.value ?? 0;
    const target=adult?1:0;
    const s=spiritOf(pet);
    const duration = Math.max(1, Math.round(Math.abs(target-was)*1870));
    const time = stage.current?.getPlaybackTelemetry()?.sceneTimeMs;
    if (time !== undefined && target !== was && !reduced()) {
      effectCommand({ op:'play', id:'evolve-' + pet, startMs:Math.round(time + delay),
        tracks:[transfer(s,true,duration,!adult)] });
    }
    ease(pet,target,duration,f=>groupPose(stage.current!,s,f),{timed:true,delay});
  }

  function evolve(pet: string) {
    setPaused(false);
    const next = new Set(adults);
    if (next.has(pet)) next.delete(pet);
    else next.add(pet);
    setAdults(next);
    grow(pet, next.has(pet));
  }

  function evolveAll() {
    const full = adults.size === spirits.length;
    releaseCamera();
    setSelected('');
    if(camera.current) flyTo(camera.current);
    setPaused(false);
    spirits.forEach((pet,i)=>grow(pet.id,!full,i*238));
    setAdults(new Set(full ? [] : spirits.map(p => p.id)));
  }

  function stopFollow() {
    releaseCamera();
    setDetail(false);
    if (camera.current) flyTo(camera.current);
  }

  function runTrain() {
    setPaused(false);
    const movement=channels.current.get('rail');
    if (movement) cancelAnimationFrame(movement.frame);
    channels.current.delete('rail');
    if(detail) stopFollow();
    if (departing) {
      dispatch(stage.current!,actor.current,0);
      setDeparting(false);
      return;
    }
    setDeparting(true);
    let previous=4.13;
    const end=rail.duration/1000;
    // The manual button starts at the signal change, skipping the opening shot.
    ease('rail',end,rail.duration-4130,t=>{
      dispatch(stage.current!,actor.current,t,previous);
      previous=t;
      if(t>=end)setDeparting(false);
    },{initial:4.13,timed:true});
  }

  function explore(x: number, y: number) {
    if (id === 'anime') act('celebrate');
    else if (id === 'qingqiu') {
      const view = stage.current?.getInspectionMeta()?.camera;
      if(book) {
        const clicked=view && spiritAt(view,x,y);
        if(clicked) evolve(clicked.id);
        return;
      }
      const hit = view && (spirit.id==='jiuwei'?foxAt(view,x,y):ageAt(view,spirit,x,y));
      if (hit || selected) frameFox(!selected && hit ? hit : 'meeting');
    } else if (id === 'isometric' && stage.current) {
      const view=stage.current.getInspectionMeta()?.camera;
      const time=(stage.current.getPlaybackTelemetry()?.clipClockMs ?? 0)/1000;
      const hit=view && portAt(view,x,y,time);
      if(detail) stopFollow();
      else if(hit) {
        setFollow(hit.lane);
        setDetail(true);
        flyTo(hit.view);
      } else runTrain();
    }
  }

  function changeSpeed() {
    setFast(!fast);
    send({ cmd: 'setTimeScale', scale: fast ? 1 : 1.6 });
  }

  function frameScroll(preset: string) {
    send({ cmd: 'setTourPlaying', playing: preset === 'tour' });
    if (preset === 'tour') setPaused(false);
    else send({ cmd: 'selectPreset', id: preset });
  }

  function changeLight() {
    setNight(!night);
    if (id==='isometric') ease('light',night?0:1,1870,portLight,{initial:night?1:0});
    else ease('light', night ? 0 : 1, 820, value => send({ cmd: 'setNightBlend', value }));
  }

  function perform() {
    opening.current = false;
    effects.stop();
    stopChannels();
    releaseCamera();
    setDeparting(false);
    setDetail(false);
    if (id === 'qingqiu') setSelected('');
    if(id==='isometric') portLight(1);
    setPaused(false);
    setShowing(true);
  }

  function endPerformance() {
    const engine = stage.current;
    if (engine && source) {
      engine.loadVxcBytes(source.bytes);
      prepareStage(engine, id);
      applyStyle();
      engine.sendPacket({ cmd: 'setTimeScale', scale: fast ? 1.6 : 1 });
      if (id === 'particle') {
        clip('flight');
        changeShape(1);
      } else if (book) {
        for (const key of adults) {
          channels.current.set(key,{frame:0,value:1});
          groupPose(engine,spiritOf(key),1);
        }
      } else if (id === 'isometric') {
        channels.current.set('light',{frame:0,value:Number(night)});
        portLight(Number(night));
      }
      else if (id === 'hibit-3d') shot(17020);
    }
    setShowing(false);
  }

  return { switchSpirit, spirit, book, stage, camera, channels, take, holdEffect, asset, source, ready, error, setError, onLoad, paused, showing, perform, endPerformance, reducedMotion: reduced(),
    toggle: () => setPaused(!paused), freeze: () => setPaused(true), shot,
    restart: () => start(false), pulse, changeShape, act, night, changeLight, departing, runTrain, detail, follow, stopFollow, releaseCamera,
    fast, changeSpeed, effects, playMotion, position, seek, duration, selected, adults, evolve, evolveAll, explore, frameScroll, frameFox };
}

export type Player = ReturnType<typeof usePerformance>;
