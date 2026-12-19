import type { ComposeEdit } from '../bindings/ComposeEdit';
import type { Intent } from '../bindings/Intent';
import type { ListWindow } from '../bindings/ListWindow';
import type { Patch } from '../bindings/Patch';
import type { RecipientPickerPageDto } from '../bindings/RecipientPickerPageDto';
import type { RecipientPickerTab } from '../bindings/RecipientPickerTab';
import type { RecipientSuggestionDto } from '../bindings/RecipientSuggestionDto';
import type { SearchSuggestionDto } from '../bindings/SearchSuggestionDto';
import type { Snapshot } from '../bindings/Snapshot';
import type { ViewKey } from '../bindings/ViewKey';

export type WindowButton = 'minimize' | 'maximize' | 'close';

/** How the window is framed now (Rust's `window_frame.rs`). */
export interface WindowFrame {
  /** Rounded corners: a window floating freely, on Linux. */
  rounded: boolean;
  radius_px: number;
  maximized: boolean;
  /** The window buttons the page draws at each end of its title bar; null
   * where the system draws a title bar of its own. */
  buttons: { start: WindowButton[]; end: WindowButton[] } | null;
}

/** What the page's title bar asks of its own window. */
export type WindowAction = 'drag' | 'minimize' | 'toggle_maximize' | 'close';

/** A file drag over the window, from the system. Positions are in the
 * window's pixels as Tauri reports them. */
export type FileDragEvent =
  | { type: 'over'; x: number; y: number }
  | { type: 'drop'; x: number; y: number; paths: string[] }
  | { type: 'leave' };

/** Everything the front end asks of the Rust side. Components receive it
 * through context, so tests and the screenshot run swap in a fake. */
export interface Ipc {
  appReady(): Promise<Snapshot>;
  intent(intent: Intent): Promise<void>;
  listWindow(view: ViewKey, start: number, len: number): Promise<ListWindow>;
  /** For the word at `cursor`, counted as the DOM counts it. */
  searchSuggestions(text: string, cursor: number): Promise<SearchSuggestionDto[]>;
  /** What a recipient field offers for the `text` typed in it. */
  recipientSuggestions(text: string): Promise<RecipientSuggestionDto[]>;
  /** Rows `offset..offset + limit` of the recipient picker's list. */
  recipientPicker(tab: RecipientPickerTab, query: string, offset: number, limit: number): Promise<RecipientPickerPageDto>;
  /** The text that takes the place of `selection` after a toolbar edit
   * (GNOME's rules, in Rust). Refused when the selection or table is too big. */
  composeEdit(edit: ComposeEdit, selection: string): Promise<string>;
  /** Send a picture from the clipboard for composer `composer`, as raw bytes
   * (never JSON). Rust checks what they are and how big. */
  attachPasted(composer: number, bytes: Uint8Array): Promise<void>;
  /** Calls `onDrag` as files are dragged over the window and dropped on it;
   * resolves to a function that stops it. Not on Windows, where it never calls. */
  onFileDrag(onDrag: (event: FileDragEvent) => void): Promise<() => void>;
  /** Calls `onPatch` for every patch; resolves to a function that stops it. */
  onPatch(onPatch: (patch: Patch) => void): Promise<() => void>;
  windowFrame(): Promise<WindowFrame>;
  /** Moves, minimizes, maximizes or closes this window. */
  windowAction(action: WindowAction): Promise<void>;
  /** Calls `onFrame` whenever the frame changes; resolves to a function that stops it. */
  onWindowFrame(onFrame: (frame: WindowFrame) => void): Promise<() => void>;
}
