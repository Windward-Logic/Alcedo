import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { App } from './App';
import { IpcContext } from './ipc/context';
import { currentWindowLabel, tauriIpc } from './ipc/tauri';
import { sendIntent } from './ipc/context';
import type { Ipc } from './ipc/types';
import { WindowFrameProvider } from './components/TitleBar';
import { ExtensionToasts } from './extension/ExtensionToasts';
import { extensionRegistry } from './extension/registry';
import type { WebExtension } from './extension/types';
import { MessageWindowApp } from './MessageWindowApp';
import { PopOutApp } from './PopOut';
import { composerOfWindow, messageOfWindow } from './windowRole';
import './styles.css';

/** Which page the window shows, from its label. */
type Page = { kind: 'main' } | { kind: 'composer'; message: number } | { kind: 'message'; message: number };

interface Start {
  ipc: Ipc;
  page: Page;
}

function pageOf(label: string): Page {
  const composer = composerOfWindow(label);
  if (composer !== null) return { kind: 'composer', message: composer };
  const message = messageOfWindow(label);
  if (message !== null) return { kind: 'message', message };
  return { kind: 'main' };
}

/** The screenshot run (`npm run screens`) feeds a recorded snapshot instead of
 * a Rust back end; that code is left out of normal builds. */
async function chooseStart(): Promise<Start> {
  if (import.meta.env.VITE_SCREENSHOT_FIXTURE) {
    const { fixtureIpc } = await import('./test/fixtureIpc');
    return { ipc: fixtureIpc(), page: { kind: 'main' } };
  }
  return { ipc: tauriIpc, page: pageOf(currentWindowLabel()) };
}

/** Starts the page. The free app calls it with no extensions (`entry.tsx`);
 * a build with extensions calls it with theirs. Window-label routing is the
 * same either way. */
export function bootstrap(extensions: WebExtension[]): void {
  const root = document.getElementById('root');
  if (!root) throw new Error('index.html has no #root');

  void chooseStart().then(({ ipc, page }) => {
    extensionRegistry.install(extensions, (intent) => sendIntent(ipc, intent));
    createRoot(root).render(
      <StrictMode>
        <IpcContext.Provider value={ipc}>
          <WindowFrameProvider>
            {page.kind === 'composer' ? (
              <PopOutApp composer={page.message} />
            ) : page.kind === 'message' ? (
              <MessageWindowApp message={page.message} />
            ) : (
              <>
                <App />
                <ExtensionToasts />
              </>
            )}
          </WindowFrameProvider>
        </IpcContext.Provider>
      </StrictMode>,
    );
  });
}
