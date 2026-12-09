import { createContext, useContext } from 'react';

import type { Ipc } from './types';

export const IpcContext = createContext<Ipc | null>(null);

export function useIpc(): Ipc {
  const ipc = useContext(IpcContext);
  if (!ipc) throw new Error('useIpc outside IpcContext');
  return ipc;
}

/** Send an intent; a refusal means the screen was stale, which the next
 * patch fixes, so it is only logged. */
export function sendIntent(ipc: Ipc, intent: Parameters<Ipc['intent']>[0]): void {
  ipc.intent(intent).catch((error: unknown) => {
    console.debug('intent refused', intent.type, error);
  });
}
