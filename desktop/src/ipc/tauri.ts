// The only module that talks to Tauri. Rust never sends engine types or
// bytes here: only the DTOs in ../bindings.
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';

import type { Patch } from '../bindings/Patch';
import type { Ipc, WindowFrame } from './types';

const PATCH_EVENT = 'alcedo://patch';
const FRAME_EVENT = 'alcedo://window-frame';

/** The label Rust gave this window: "main" or "composer-<id>". */
export function currentWindowLabel(): string {
  return getCurrentWebview().label;
}

export const tauriIpc: Ipc = {
  appReady: () => invoke('app_ready'),
  intent: (intent) => invoke('intent', { intent }),
  listWindow: (view, start, len) => invoke('list_window', { view, start, len }),
  searchSuggestions: (text, cursor) => invoke('search_suggestions', { text, cursor }),
  recipientSuggestions: (text) => invoke('recipient_suggestions', { text }),
  recipientPicker: (tab, query, offset, limit) => invoke('recipient_picker', { tab, query, offset, limit }),
  composeEdit: (edit, selection) => invoke('compose_edit', { edit, selection }),
  attachPasted: (composer, bytes) =>
    invoke('attach_pasted', bytes, { headers: { 'x-alcedo-composer': String(composer) } }),
  onFileDrag: (onDrag) =>
    getCurrentWebview().onDragDropEvent((event) => {
      const drag = event.payload;
      if (drag.type === 'leave') onDrag({ type: 'leave' });
      else if (drag.type === 'drop') onDrag({ type: 'drop', x: drag.position.x, y: drag.position.y, paths: drag.paths });
      else onDrag({ type: 'over', x: drag.position.x, y: drag.position.y });
    }),
  onPatch: (onPatch) => listen<Patch>(PATCH_EVENT, (event) => onPatch(event.payload)),
  windowFrame: () => invoke('window_frame'),
  windowAction: (action) => invoke('window_action', { action }),
  onWindowFrame: (onFrame) => listen<WindowFrame>(FRAME_EVENT, (event) => onFrame(event.payload)),
};
