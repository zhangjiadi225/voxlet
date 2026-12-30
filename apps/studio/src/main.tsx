import React, { lazy, Suspense } from 'react';
import ReactDOM from 'react-dom/client';
import './studio.css';
import { I18nProvider } from './shared/i18n';
import { Playground } from './features/playground';

const params = new URLSearchParams(location.search);
const studio = params.get('studio');
const show = params.get('show');
const work = show ?? params.get('work');
const Workbench = lazy(() => import('./App').then(module => ({ default: module.App })));

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <I18nProvider>
      {studio === null ? <Playground show={work === 'shanhai' ? 'qingqiu' : work} autoplay={show !== null} /> :
        <Suspense fallback={null}><Workbench initialAsset={studio} /></Suspense>}
    </I18nProvider>
  </React.StrictMode>
);
