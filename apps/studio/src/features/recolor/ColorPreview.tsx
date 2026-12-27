import { useEffect, useRef, useState } from 'react';
import { VoxletStage, type VoxletStageHandle } from '@voxlet/web';
import { IconPlay, IconStop, useI18n } from '../../shared';
import { framing } from '../projects/framing';
import type { Drawing } from './drawing';
import { restoreScene, type SceneState } from '../projects/scene';
import { loadStudioWasm } from '../viewport/studioWasm';
import { problemText } from '../projects/problem';

interface Props {
  scene: SceneState;
  drawing: Drawing;
  source: Uint8Array;
  candidate?: Uint8Array;
  pending: boolean;
  action: string;
  time: number;
  playing: boolean;
  play: (motion: boolean) => void;
  ready: (bytes?: Uint8Array) => void;
}

export function ColorPreview({ scene, drawing, source, candidate, pending, action, time, playing, play, ready }: Props) {
  const { tr, lang } = useI18n();
  const stage = useRef<VoxletStageHandle>(null);
  const actor = drawing.cast.actors[scene.actor];
  const ref = drawing.cast.assets[actor.asset];
  const view = drawing.documents[actor.asset].source.representations[ref.rep];
  const height = view.kind === 'pixels' && !view.live && view.world_height;
  const initial = height && scene.camera.ortho_height_voxels >= 2 * height * (actor.scale ?? 1) ? 2 : 1;
  const [zoom, setZoom] = useState(initial);
  const camera = useRef({ ...scene.camera, ortho_height_voxels: scene.camera.ortho_height_voxels / initial });
  const drag = useRef<{ x: number; y: number; view: ReturnType<typeof framing> } | null>(null);
  const [original, setOriginal] = useState(false);
  const [loaded, setLoaded] = useState<Uint8Array>();
  const [error, setError] = useState('');
  // Keep the previous picture while the next tint is rendering, never
  // eligible for approval until the worker and stage agree on the new bytes.
  const bytes = original ? source : candidate ?? (pending && loaded ? loaded : source);

  useEffect(() => {
    if (loaded !== bytes || !stage.current) return;
    try {
      // Restore the other actors' original phases after testing playback.
      // Comparisons and the exported scene must start with the same cast.
      for (const [id, other] of Object.entries(drawing.cast.actors)) {
        if (id !== scene.actor && other.action) stage.current.sendPacket({
          cmd: 'seekActorTimeMs', actor_id: id, clip_id: other.action, time_ms: other.phase_ms ?? 0,
        });
      }
      restoreScene(stage.current, { ...scene, camera: camera.current, clip: action, time: playing ? 0 : time });
      setError('');
      ready(bytes);
    } catch (e) {
      setError(problemText(e, lang));
      ready(undefined);
    }
    return () => ready(undefined);
  }, [bytes, loaded, drawing, scene, action, time, playing, lang, ready]);

  // Only this preview camera can move. Drag in the image plane, including
  // its vertical axis for flat front-view drawings.
  const move = (next: SceneState['camera']) => {
    camera.current = next;
    stage.current?.sendPacket({ cmd: 'setCamera', ...next });
  };

  return <div className="vx-color-view">
    <div className="vx-color-canvas" aria-busy={pending}
      onPointerDown={e => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { x: e.clientX, y: e.clientY, view: framing(camera.current) };
      }}
      onPointerMove={e => {
        const d = drag.current;
        if (!d) return;
        const h = e.currentTarget.clientHeight;
        move({ ...camera.current, target: d.view.point((d.x - e.clientX) / h, (e.clientY - d.y) / h, 0) });
      }}
      onLostPointerCapture={() => { drag.current = null; }}>
      <VoxletStage ref={stage} wasmModuleLoader={loadStudioWasm} bundleBytes={bytes}
        className="vx-color-stage" pixelUpscale={scene.upscale} interactive={false} transparent paused={!playing} morphOnSwitch={false}
        onSourceLoaded={setLoaded} onError={message => { setError(message); ready(undefined); }} />
      {pending && bytes !== source && <small>{tr('Updating…', '更新中…')}</small>}
      {error && <span role="alert">{error}</span>}
    </div>
    <div className="vx-color-row">
      <button className="vx-btn" type="button" onClick={() => play(!playing)}>
        {playing ? <IconStop size={12} /> : <IconPlay size={12} />}
        {playing ? tr('Stop', '停止') : tr('Play action', '播放动作')}</button>
      <span className="vx-color-clock">{!playing && `${time} ms`}</span>
      <div className="vx-color-switch" title={tr('Preview zoom · drag to pan, click to center', '仅放大预览 · 拖拽平移，点击居中')}>
        {[1, 2, 3].map(scale => <button key={scale} type="button" aria-pressed={zoom === scale}
          onClick={() => {
            setZoom(scale);
            move({ ...scene.camera, ortho_height_voxels: scene.camera.ortho_height_voxels / scale });
          }}>{scale}×</button>)}
      </div>
      <div className="vx-color-switch">
        <button type="button" aria-pressed={bytes === source} onClick={() => setOriginal(true)}>
          {tr('Before', '原稿')}</button>
        <button type="button" aria-pressed={bytes !== source} disabled={!candidate}
          onClick={() => setOriginal(false)}>{tr('After', '试改')}</button>
      </div>
    </div>
  </div>;
}
