import { useEffect, useState } from 'react';

import type { Ipc } from '../ipc/types';
import type { Screen } from './screen';
import { ScreenSync } from './sync';

/** The current screen, or null until the first snapshot arrives. A page
 * reload starts over with a new snapshot, so it comes back the same. */
export function useScreen(ipc: Ipc): Screen | null {
  const [screen, setScreen] = useState<Screen | null>(null);
  useEffect(() => {
    const sync = new ScreenSync(ipc, setScreen);
    void sync.start();
    return () => sync.stop();
  }, [ipc]);
  return screen;
}
