import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { App } from './App';
import { IpcContext } from './ipc/context';
import { currentWindowLabel, tauriIpc } from './ipc/tauri';
import type { Ipc } from './ipc/types';
import { PopOutApp } from './PopOut';
import { composerOfWindow } from './windowRole';
import './styles.css';

interface Start {
  ipc: Ipc;
  /** The message this window is for, or null for the main window. */
  composer: number | null;
}

/** The screenshot run (`npm run screens`) feeds a recorded snapshot instead of
 * a Rust back end; that code is left out of normal builds. */
async function chooseStart(): Promise<Start> {
  if (import.meta.env.VITE_SCREENSHOT_FIXTURE) {
    const { fixtureIpc } = await import('./test/fixtureIpc');
    return { ipc: fixtureIpc(), composer: null };
  }
  return { ipc: tauriIpc, composer: composerOfWindow(currentWindowLabel()) };
}

const root = document.getElementById('root');
if (!root) throw new Error('index.html has no #root');

void chooseStart().then(({ ipc, composer }) => {
  createRoot(root).render(
    <StrictMode>
      <IpcContext.Provider value={ipc}>{composer === null ? <App /> : <PopOutApp composer={composer} />}</IpcContext.Provider>
    </StrictMode>,
  );
});
