// The only module that talks to Tauri. Rust never sends engine types or
// bytes here: only the DTOs in ../bindings.
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import type { Patch } from '../bindings/Patch';
import type { Ipc, WindowFrame } from './types';

const PATCH_EVENT = 'alcedo://patch';
const FRAME_EVENT = 'alcedo://window-frame';

export const tauriIpc: Ipc = {
  appReady: () => invoke('app_ready'),
  intent: (intent) => invoke('intent', { intent }),
  listWindow: (view, start, len) => invoke('list_window', { view, start, len }),
  searchSuggestions: (text, cursor) => invoke('search_suggestions', { text, cursor }),
  recipientSuggestions: (text) => invoke('recipient_suggestions', { text }),
  recipientPicker: (tab, query, offset, limit) => invoke('recipient_picker', { tab, query, offset, limit }),
  composeEdit: (edit, selection) => invoke('compose_edit', { edit, selection }),
  onPatch: (onPatch) => listen<Patch>(PATCH_EVENT, (event) => onPatch(event.payload)),
  windowFrame: () => invoke('window_frame'),
  onWindowFrame: (onFrame) => listen<WindowFrame>(FRAME_EVENT, (event) => onFrame(event.payload)),
};
