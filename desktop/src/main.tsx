import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { App } from './App';
import { IpcContext } from './ipc/context';
import { tauriIpc } from './ipc/tauri';
import type { Ipc } from './ipc/types';
import './styles.css';

/** The screenshot run (`npm run screens`) feeds a recorded snapshot instead of
 * a Rust back end; that code is left out of normal builds. */
async function chooseIpc(): Promise<Ipc> {
  if (import.meta.env.VITE_SCREENSHOT_FIXTURE) {
    const { fixtureIpc } = await import('./test/fixtureIpc');
    return fixtureIpc();
  }
  return tauriIpc;
}

const root = document.getElementById('root');
if (!root) throw new Error('index.html has no #root');

void chooseIpc().then((ipc) => {
  createRoot(root).render(
    <StrictMode>
      <IpcContext.Provider value={ipc}>
        <App />
      </IpcContext.Provider>
    </StrictMode>,
  );
});
