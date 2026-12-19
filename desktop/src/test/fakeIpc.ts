import { vi } from 'vitest';

import type { ComposeEdit } from '../bindings/ComposeEdit';
import type { Patch } from '../bindings/Patch';
import type { RecipientPickerPageDto } from '../bindings/RecipientPickerPageDto';
import type { RecipientPickerTab } from '../bindings/RecipientPickerTab';
import type { RecipientSuggestionDto } from '../bindings/RecipientSuggestionDto';
import type { SearchSuggestionDto } from '../bindings/SearchSuggestionDto';
import type { Snapshot } from '../bindings/Snapshot';
import type { FileDragEvent, Ipc, WindowAction, WindowFrame } from '../ipc/types';
import { standardScreen } from './screenFixture';

/** An Ipc whose answers come from the recorded screen; `emit` plays a patch. */
export function fakeIpc(snapshot: Snapshot = standardScreen.snapshot, rows = standardScreen.window.rows) {
  let listener: ((patch: Patch) => void) | null = null;
  let dragListener: ((event: FileDragEvent) => void) | null = null;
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
    searchSuggestions: vi.fn(async (text: string, cursor: number): Promise<SearchSuggestionDto[]> => {
      void text;
      void cursor;
      return [];
    }),
    recipientSuggestions: vi.fn(async (text: string): Promise<RecipientSuggestionDto[]> => {
      void text;
      return [];
    }),
    recipientPicker: vi.fn(async (tab: RecipientPickerTab, query: string, offset: number, limit: number): Promise<RecipientPickerPageDto> => {
      void [tab, query, offset, limit];
      return { items: [], total: 0 };
    }),
    composeEdit: vi.fn(async (edit: ComposeEdit, selection: string): Promise<string> => `${edit.kind}(${selection})`),
    attachPasted: vi.fn(async (composer: number, bytes: Uint8Array) => {
      void [composer, bytes];
    }),
    onFileDrag: vi.fn(async (onDrag: (event: FileDragEvent) => void) => {
      dragListener = onDrag;
      return () => {
        dragListener = null;
      };
    }),
    onPatch: vi.fn(async (onPatch: (patch: Patch) => void) => {
      listener = onPatch;
      return () => {
        listener = null;
      };
    }),
    windowFrame: vi.fn(async (): Promise<WindowFrame> => ({ rounded: false, radius_px: 15, maximized: false, buttons: null })),
    windowAction: vi.fn(async (action: WindowAction) => void action),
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
    /** Play a file drag over the window. */
    drag(event: FileDragEvent) {
      dragListener?.(event);
    },
  };
}
