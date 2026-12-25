import React from 'react';
import ReactDOM from 'react-dom/client';
import './studio.css';
import { App } from './App';
import { I18nProvider } from './shared';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <I18nProvider>
      <App />
    </I18nProvider>
  </React.StrictMode>
);
