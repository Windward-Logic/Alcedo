// The front end over a recorded screen instead of Rust, through Tauri's own
// IPC mocks, so the real `ipc/tauri.ts` path is what runs. Used by the
// screenshot check (`npm run screens`).
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';

import type { Intent } from '../bindings/Intent';
import type { ListWindow } from '../bindings/ListWindow';
import { tauriIpc } from '../ipc/tauri';
import type { Ipc } from '../ipc/types';
import { standardScreen } from './screenFixture';

export function fixtureIpc(): Ipc {
  // `?shot=…` draws another recorded screen than the first.
  const shots = {
    multi: standardScreen.multi_select,
    toast: standardScreen.toast_undo,
    picker: standardScreen.move_picker,
    menu: standardScreen.row_menu,
    'folder-menu': standardScreen.folder_menu,
    'folder-editor': standardScreen.folder_editor,
    columns: standardScreen.column_menu,
    conversations: standardScreen.conversations,
    search: standardScreen.search,
    'main-menu': standardScreen.main_menu,
    palette: standardScreen.palette,
    activity: standardScreen.activity,
  };
  const shot = new URLSearchParams(location.search).get('shot');
  const { snapshot, window } = shots[shot as keyof typeof shots] ?? standardScreen;
  const { documents } = standardScreen;
  // A plain browser cannot load alcedo-mail:// addresses; serve each
  // recorded document from a blob URL instead.
  const blobUrl = (url: string | null) => {
    const html = url === null ? undefined : documents[url];
    return html === undefined ? null : URL.createObjectURL(new Blob([html], { type: 'text/html' }));
  };
  const readingPane = import.meta.env.VITE_SCREENSHOT_READING_PANE === 'right' ? 'right' : snapshot.settings.reading_pane;
  const shown = {
    ...snapshot,
    // A menu opens where the pointer is, so it arrives after a right-click.
    menu: null,
    settings: { ...snapshot.settings, reading_pane: readingPane },
    reader: snapshot.reader && { ...snapshot.reader, doc_url: blobUrl(snapshot.reader.doc_url) },
  };
  mockIPC(
    (command, args) => {
      switch (command) {
        case 'app_ready':
          return shown;
        case 'list_window': {
          const { start, len } = args as { start: number; len: number };
          const slice: ListWindow = { ...window, start, rows: window.rows.slice(start, start + len) };
          return slice;
        }
        case 'recipient_suggestions':
          return [];
        case 'recipient_picker':
          return { items: [], total: 0 };
        case 'search_suggestions':
          return standardScreen.search_suggestions;
        case 'intent': {
          const { intent } = args as { intent: Intent };
          const opensMenu =
            ['OpenRowMenu', 'OpenFolderMenu', 'OpenColumnMenu', 'OpenViewOptions', 'OpenReplyMenu', 'OpenForwardMenu'].includes(intent.type) ||
            (intent.type === 'RunAction' && intent.id === 'app.main-menu');
          if (opensMenu) {
            const kind = { type: 'Menu', menu: snapshot.menu };
            void emit('alcedo://patch', { seq: shown.seq + 1, kind });
          }
          return null;
        }
        case 'window_frame':
          return { rounded: false, radius_px: 15, maximized: false, buttons: null };
        default:
          return undefined;
      }
    },
    { shouldMockEvents: true },
  );
  return tauriIpc;
}
