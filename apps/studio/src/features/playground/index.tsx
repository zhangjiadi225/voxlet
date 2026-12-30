import { featuredPresentation } from '../../registries/featured/presentation';
import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { ArrowUpRight, ChevronLeft, ChevronRight, Grid2X2, Maximize, Minimize, Rotate3D, Sparkles } from 'lucide-react';
import { VoxletStage, type VoxletCamera } from '@voxlet/web';
import { BESTIARY, COLLECTION, FEATURED, loadScroll, type Exhibit } from '../../registries/featured';
import { portScale, scaleShot } from '../../registries/featured/nightport';
import { STAR_FIELD } from '../../shared/assetUrl';
import { useI18n } from '../../shared/i18n';
import { loadStudioWasm } from '../../shared/studioWasm';
import { LibraryCache } from '../projects/libraryCache';
import { Ambience } from './direction/Ambience';
import { EclipseLight, PerformanceTrack, scores } from './direction';
import { Library } from './Library';
import { IconButton, Transport } from './controls';
import { usePerformance } from './usePerformance';
import { loadExhibit } from './sources';
import { turnFoxView } from './stage';
import { featureScore } from './direction/score';
import { WorkControls } from './WorkControls';
import './playground.css';

export function Playground({ show, autoplay }: { show: string | null; autoplay: boolean }) {
  const [cache] = useState(() => new LibraryCache());
  const [program, setProgram] = useState(() => !autoplay || matchMedia('(prefers-reduced-motion: reduce)').matches
    ? null : show);
  const [work, setWork] = useState(() => {
    if (show === 'qingqiu') {
      const name = new URLSearchParams(location.search).get('spirit');
      const spirit = BESTIARY.find(work => work.spirit === name);
      if (spirit) return spirit;
    }
    return FEATURED.find(item => item.id === show) ?? FEATURED[0];
  });
  const [retry, setRetry] = useState(0);
  const [library, setLibrary] = useState(false);
  const [focus, setFocus] = useState(false);
  const [scroll, setScroll] = useState<Exhibit>();
  const [missing, setMissing] = useState(false);
  useEffect(() => {
    const request = new AbortController();
    void loadScroll(request.signal).catch(() => undefined).then(entry => {
      if (request.signal.aborted) return;
      if (!entry) return setMissing(true);
      setScroll(entry);
      if (show === 'qingming') setWork(entry);
    });
    return () => request.abort();
  }, [show]);
  const reel = scroll ? [...FEATURED, scroll] : FEATURED;
  const index = reel.findIndex(item => item.id === work.id);
  const { tr, lang, toggleLang } = useI18n();
  const nextUp = program === 'all' ? FEATURED[index + 1] : undefined;
  const step = (by: number) => {
    setProgram(null);
    const next = index < 0 ? (by > 0 ? 0 : reel.length - 1) : (index + by + reel.length) % reel.length;
    setWork(reel[next]);
  };
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (library || event.metaKey || event.altKey || event.ctrlKey) return;
      if (event.key === 'Escape') setFocus(false);
      if (event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement) return;
      if (event.key === 'ArrowRight') step(1);
      if (event.key === 'ArrowLeft') step(-1);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [index, library, scroll]);

  if (show === 'qingming' && !scroll) return <main className="pg pg-wait" role="status">
    {missing ? tr('Qingming has not been prepared.', '当前环境尚未准备清明上河图。') : tr('Loading Qingming', '正在打开清明上河图')}
    {missing && <a href={'?lang=' + lang}>{tr('Back', '返回')}</a>}
  </main>;

  return <main className="pg" data-work={work.id} data-spirit={work.spirit} data-focus={focus}
    style={{ '--star-field': STAR_FIELD } as CSSProperties}>
    <header className="pg-head">
      <div className="pg-brand"><svg viewBox="0 0 27 27" aria-hidden="true">
        <path fill="currentColor" d="M0 18h9v9H0zm9-9h9v9H9z" /><path fill="var(--sun)" d="M18 0h9v9h-9z" />
      </svg>Voxlet<span>Playground</span></div>
      <nav>
        <button onClick={() => setLibrary(true)} aria-haspopup="dialog"><Grid2X2 />{tr('Collection', '作品库')}</button>
        <a href={'?lang=' + lang + '&studio=' + work.asset.id} target="_blank" rel="noopener">
          {tr('Studio', '工作台')}<ArrowUpRight />
        </a>
        <button onClick={toggleLang} aria-label={tr('中文', 'English')}>{tr('中', 'EN')}</button>
      </nav>
    </header>
    {/* Keep one stage for all spirits so the renderer can retain shared scenery. */}
    <Performance work={work} key={work.id + retry}
      chooseSpirit={name=>{
        const next=BESTIARY.find(w=>w.spirit===name);
        if(next) {
          const url=new URL(location.href);
          url.searchParams.delete('show');
          url.searchParams.set('work','qingqiu');
          url.searchParams.set('spirit',name);
          history.replaceState(null,'',url);
          setWork(next);
        }
      }} cache={cache} covered={library}
      autoplay={program === 'all' || (program === work.id && !!scores[work.id])} nextUp={nextUp}
      finish={advance => { if (advance && nextUp) setWork(nextUp); else setProgram(null); }}
      retry={() => setRetry(n => n + 1)} />
    <aside className="pg-arrows">
      <IconButton label={tr('Previous work', '上一件')} action={() => step(-1)}><ChevronLeft /></IconButton>
      <IconButton label={tr('Next work', '下一件')} action={() => step(1)}><ChevronRight /></IconButton>
    </aside>
    <div className="pg-focus">
      <IconButton label={focus ? tr('Show controls', '显示控件') : tr('Hide controls', '沉浸模式')}
        action={() => setFocus(!focus)}>{focus ? <Minimize /> : <Maximize />}</IconButton>
    </div>
    <nav className="pg-reel" aria-label={tr('Featured', '精选作品')}>
      {reel.map(item => <button key={item.id} onClick={() => { if (work.id !== item.id) setWork(item); }} data-id={item.id}
        aria-label={tr(...item.title)} aria-current={item.id === work.id}>
        <img src={item.image} alt="" draggable={false} />
        <span>{item.id === 'hibit-3d' ? tr('Midnight', '画出星夜') :
          item.id === 'qingqiu' ? tr('Bestiary', '山海经') : tr(...item.title)}</span>
      </button>)}
    </nav>
    {library && <Library works={scroll ? [...COLLECTION, scroll] : COLLECTION} current={work} close={() => setLibrary(false)}
      choose={item => { setLibrary(false); if (item.id !== work.id) setWork(item); }} />}
  </main>;
}

function Performance({ work, chooseSpirit, cache, covered, retry, autoplay, nextUp, finish }: {
  autoplay: boolean; nextUp?: Exhibit; chooseSpirit:(name:string)=>void; finish: (advance: boolean) => void;
  work: Exhibit; cache: LibraryCache; covered: boolean; retry: () => void;
}) {
  const { tr } = useI18n();
  const player = usePerformance(work, cache);
  const { stage, ready, asset, source, error } = player;
  const orbit = asset.category === '3d-voxel' && !asset.isMacroScene;
  const [painted, setPainted] = useState('');
  const revealed = ready && painted === asset.id;
  useEffect(() => {
    if (!ready) return;
    const frame = requestAnimationFrame(() => setPainted(asset.id));
    return () => cancelAnimationFrame(frame);
  }, [ready, asset.id]);
  const available = 'gpu' in navigator;
  const label = tr(...work.title);
  const tap = useRef<{ x: number; y: number; id: number; drag?: VoxletCamera } | undefined>(undefined);
  const lights = useRef<HTMLCanvasElement>(null);
  const score = featureScore(work.id,work.spirit);
  const showing = player.showing && ready;
  const lunar = work.id === 'particle' && player.effects.effect === 'eclipse' && ready && !showing;
  useEffect(() => {
    if (autoplay && ready) player.perform();
  }, [autoplay, ready]);

  // During continuous playback, prepare just the next work in advance.
  // Foreground loading owns retry and errors.
  useEffect(() => {
    if (!showing || !nextUp) return;
    const request = new AbortController();
    void loadExhibit(cache, nextUp.asset, request.signal).catch(() => {});
    return () => request.abort();
  }, [showing, nextUp, cache]);
  const end = (advance: boolean) => {
    if (!advance || !nextUp) player.endPerformance();
    finish(advance);
  };
  const fox = work.id === 'qingqiu';
  const city=work.id==='isometric';
  const framed=fox||city;
  const presentation = featuredPresentation(work.asset.id);
  const scene = framed || work.id === 'anime';
  const hint = work.spirit==='lake' ? tr('Tap to evolve · Drag to turn', '点神兽进化 · 拖动转动视角')
    : fox ? tr('Tap to focus · Drag to turn', '点神兽看近景 · 拖动转动视角')
    : work.id === 'isometric' ? tr('Tap to visit · Scroll to zoom', '点店铺近看 · 滚轮缩放')
    : work.id === 'anime' ? tr('Tap to play · Drag to orbit', '点她互动 · 拖动环视')
    : tr('Drag to rotate', '拖动旋转');
  return <section className="pg-work" aria-label={label} data-ready={revealed && !error} data-detail={player.detail || !!player.selected} data-night={player.night} data-showing={showing || (autoplay && available && !error)} data-effect={player.effects.effect}>
    <div className="pg-space">
      <div className="pg-frame"
        onWheel={event=>{
          if(!city||!ready||showing||event.ctrlKey)return;
          const engine=stage.current;
          const raw=engine?.getInspectionMeta()?.camera;
          const view=raw && scaleShot(raw,1/portScale);
          if(!view||!engine)return;
          player.releaseCamera();
          const h=view.ortho_height_voxels;
          const next=Math.max(16,Math.min(98,h*Math.exp(event.deltaY*.0017)));
          const {left,top,width,height}=event.currentTarget.getBoundingClientRect();
          const f=next<h?(h-next)/height:0;
          const relax=next>h?(98-next)/(98-h):1;
          const [x,y,z]=view.target;
          engine.sendPacket({cmd:'setCamera',...scaleShot({...view,ortho_height_voxels:next,target:[
            Math.min(88-next*.88,Math.max(-88+next*.88,(x+(event.clientX-left-width*.5)*f)*relax)),
            y*relax, Math.min(99-next*.48,Math.max(next*.46,47.2+(z-47.2+(top+height*.5-event.clientY)*f)*relax))]})});
        }}
        onPointerDownCapture={event => {
          if (showing || event.button !== 0) return;
          if (scene) {
            if (framed && (!ready || !event.isPrimary)) return;
            if (framed) event.currentTarget.setPointerCapture(event.pointerId);
            else player.releaseCamera();
            tap.current = { x: event.clientX, y: event.clientY, id: event.pointerId };
          }
          if (work.id === 'hibit-3d' && ready) player.freeze();
        }}
        onPointerMoveCapture={event => {
          const start = tap.current;
          if (!framed || showing || !start || start.id !== event.pointerId) return;
          const dx = event.clientX - start.x, dy = event.clientY - start.y;
          if (!start.drag) {
            if (Math.hypot(dx, dy) <= 5) return;
            player.releaseCamera();
            start.drag = stage.current?.getInspectionMeta()?.camera;
            if (!start.drag) return;
          }
          const { width, height } = event.currentTarget.getBoundingClientRect();
          if (width && height) stage.current?.sendPacket({ cmd: 'setCamera', ...turnFoxView(start.drag, dx / width, dy / height, player.book,city) });
        }}
        onWheelCapture={() => { if (scene && !fox && !showing) player.releaseCamera(); }}
        onPointerCancel={event => { if (tap.current?.id === event.pointerId) tap.current = undefined; }}
        onPointerUpCapture={event => {
          const start = tap.current;
          if (!start || start.id !== event.pointerId) return;
          tap.current = undefined;
          if (!scene || showing || start.drag || Math.hypot(event.clientX - start.x, event.clientY - start.y) > 5) return;
          const { left, top, width, height } = event.currentTarget.getBoundingClientRect();
          player.explore((event.clientX - left - width / 2) / height, .5 - (event.clientY - top) / height);
        }}
        style={{ '--ratio': work.aspect } as CSSProperties}>
        {(!revealed || error) && <img alt={label} className="pg-poster" src={work.image} />}
        {available && !error && <VoxletStage ref={stage} wasmModuleLoader={loadStudioWasm}
          bundleBytes={source?.bytes} onSourceLoaded={player.onLoad} onError={player.setError}
          transparent={!asset.isMacroScene} pixelUpscale={asset.upscale} interactive={!framed && !showing && !lunar && (orbit || !!asset.isMacroScene)}
          defaultDragMode={orbit ? 'orbit' : 'pan'} paused={player.paused || covered}
          surfelSampling={presentation?.sampling}
          rawSurfelColor={presentation?.raw}
          className="pg-live" style={{ imageRendering: asset.category === '2d-sprite' && !asset.hasLiveLayers ? 'pixelated' : 'auto' }} />}
        {showing && <canvas className="pg-lights" aria-hidden="true" ref={lights} />}
        {lunar && <EclipseLight player={player} />}
        {scene && !showing && ready && <Ambience key={player.take} player={player} id={work.id} />}
      </div>
    </div>
    {showing && <PerformanceTrack work={work} player={player} lights={lights} end={end} />}
    {!showing && score && ready && <button className="pg-special" onClick={player.perform}
      title={tr('Play performance', '播放招牌演出')}><Sparkles />{tr(...score.name)}</button>}
    <div className="pg-caption">
      <h1 aria-live="polite">{label}</h1>
      {orbit && !lunar && revealed && !error && <span><Rotate3D />{hint}</span>}
      {asset.localOnly && <span>{tr('Drag to pan · Non-commercial only', '拖动平移 · 仅限非商业演示')}</span>}
    </div>
    <div className="pg-panel" inert={!ready && !error && available} aria-busy={!ready && !error && available}>
      {!available || error ? <div className="pg-feedback" role="status">
        <span title={error}>{!available ? tr('Preview only · WebGPU required for interaction', '静态预览 · 互动需要浏览器支持 WebGPU')
          : tr('Could not open this work', '作品加载失败')}</span>
        {available && <button onClick={retry}>{tr('Retry', '重试')}</button>}
      </div> : !ready && !revealed ? <div className="pg-loading" role="status">{tr('Loading', '加载中')}</div> : <>
        <Transport paused={player.paused} toggle={player.toggle} restart={player.restart} />
        <WorkControls work={work} player={player} chooseSpirit={chooseSpirit} />
      </>}
    </div>
  </section>;
}
