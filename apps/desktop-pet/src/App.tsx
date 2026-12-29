import { useEffect, useState, useSyncExternalStore } from 'react';
import { BundlePet } from './BundlePet.tsx';
import { Desktop } from './world/runtime.ts';
import { storage } from './connection/services.ts';
import { importDesign } from './creation/files.ts';
import { Home } from './shell/Home.tsx';
import { quit } from './shell/life.ts';
import './shell/home.css';

export function App() {
  const [bundle, setBundle] = useState<Uint8Array | null | undefined>(() =>
    new URLSearchParams(location.search).get('bundle')?.trim() ? null : undefined
  );
  const [desktop, setDesktop] = useState<Desktop>();
  const [failed, setFailed] = useState(false);
  const [attempt, retry] = useState(0);
  useEffect(() => {
    if (bundle !== undefined || desktop) return;
    let active = true;
    void Desktop.open(storage)
      .then((d) => {
        if (active) setDesktop(d);
      })
      .catch(() => {
        if (active) setFailed(true);
      });
    return () => {
      active = false;
    };
  }, [bundle, desktop, attempt]);
  if (bundle !== undefined) return <BundlePet initial={bundle} exit={() => setBundle(undefined)} />;
  if (!desktop && !failed) return null;
  if (!desktop)
    return (
      <div className="nest notice">
        <p role="alert">暂时读不到存档。为了保护原来的家，没有写入新数据。</p>
        <button
          onClick={() => {
            setFailed(false);
            retry((n) => n + 1);
          }}
        >
          重试
        </button>
        <button onClick={quit}>退出</button>
      </div>
    );
  return <Companion desktop={desktop} openBundle={setBundle} />;
}

function Companion({ desktop, openBundle }: { desktop: Desktop; openBundle: (b: Uint8Array) => void }) {
  const state = useSyncExternalStore(desktop.subscribe, desktop.snapshot);
  return (
    <div
      className="host"
      onDragOver={(e) => e.preventDefault()}
      onDrop={async (e) => {
        e.preventDefault();
        const file = e.dataTransfer.files?.[0];
        if (!file || state.busy || state.draft) return;
        if (file.name.toLowerCase().endsWith('.json')) {
          await importDesign(file, desktop).catch(desktop.fail);
          return;
        }
        if (!file.name.toLowerCase().endsWith('.vxc')) {
          desktop.fail('请拖入 .json 创作提案或 .vxc 播放文件。');
          return;
        }
        try {
          openBundle(new Uint8Array(await file.arrayBuffer()));
        } catch (e) {
          desktop.fail(e);
        }
      }}
    >
      <Home desktop={desktop} state={state} />
    </div>
  );
}
