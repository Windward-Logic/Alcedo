import { vi } from 'vitest';

import type { Patch } from '../bindings/Patch';
import type { Snapshot } from '../bindings/Snapshot';
import type { Ipc, WindowFrame } from '../ipc/types';
import { standardScreen } from './screenFixture';

/** An Ipc whose answers come from the recorded screen; `emit` plays a patch. */
export function fakeIpc(snapshot: Snapshot = standardScreen.snapshot) {
  let listener: ((patch: Patch) => void) | null = null;
  const rows = standardScreen.window.rows;
  const ipc = {
    appReady: vi.fn(async () => snapshot),
    intent: vi.fn(async () => {}),
    listWindow: vi.fn(async (view, start: number, len: number) => ({
      view,
      version: snapshot.list.version,
      total: snapshot.list.total,
      start,
      rows: rows.slice(start, start + len),
    })),
    onPatch: vi.fn(async (onPatch: (patch: Patch) => void) => {
      listener = onPatch;
      return () => {
        listener = null;
      };
    }),
    windowFrame: vi.fn(async (): Promise<WindowFrame> => ({ rounded: false, radius_px: 15 })),
    onWindowFrame: vi.fn(async (onFrame: (frame: WindowFrame) => void) => {
      void onFrame;
      return () => {};
    }),
  } satisfies Ipc;
  return {
    ipc,
    emit(patch: Patch) {
      listener?.(patch);
    },
  };
}
