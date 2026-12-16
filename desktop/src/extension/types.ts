// What a web extension is and what it is given. Nothing here reaches Tauri:
// an extension only ever sees the `host` below.
import type { ComponentType } from 'react';

import type { UiLanguage } from '../bindings/UiLanguage';

/** Text in the user's language; `{name}` placeholders are filled in. */
export type Translate = (text: string, values?: Record<string, string | number>) => string;

/** One extension's catalogues: source text to translation. A language it
 * lacks, or a text a catalogue lacks, shows the source text. */
export type ExtensionCatalogues = Partial<Record<UiLanguage, Readonly<Record<string, string>>>>;

/** Everything an extension's components may do. It carries no `invoke`, no
 * `Ipc` object and no other extension's channel. */
export interface ExtensionHost {
  /** Sends `payload` to this extension's Rust side (`Intent::Extension`). */
  send(payload: unknown): void;
  /** Calls `handler` for each patch this extension's Rust side forwards;
   * returns the function that stops it. */
  subscribe(handler: (payload: unknown) => void): () => void;
  /** Builds a `t` for the current UI language from this extension's own texts. */
  t: (catalogues: ExtensionCatalogues) => Translate;
  /** A short message over the bottom of the main window. */
  toast(text: string): void;
  /** Shows the extension list `id` (the id its Rust side gave the view). */
  openView(id: string): void;
}

export interface ExtensionPageProps {
  host: ExtensionHost;
}

/** A reader bar learns which message is open and nothing else of it. */
export interface ReaderBarProps extends ExtensionPageProps {
  /** The message in the main window's reader, or `null` with none. */
  messageId: number | null;
}

/** A front-end extension. Its slots: Preferences pages and groups, overlays,
 * reader bars and patches. */
export interface WebExtension {
  /** The name its Rust side registered under. */
  name: string;
  /** Pages for the Preferences tabs Rust lists, by the tab's `page`. */
  preferencesPages?: Record<string, ComponentType<ExtensionPageProps>>;
  /** Mounted once in the main window, over it: dialogs and the like. It draws
   * nothing until a patch tells it to. */
  overlays?: ComponentType<ExtensionPageProps>;
  /** Mounted above the main window's reader, not in message windows. It draws
   * nothing until told. It is remounted after an inline composer, and patches
   * are not replayed, so it asks its Rust side for its state when it mounts. */
  readerBars?: ComponentType<ReaderBarProps>;
  /** Groups under a built-in tab's own (General only, for now), by the group
   * Rust lists. Mounted each time the tab is shown. */
  preferencesGroups?: Record<string, ComponentType<ExtensionPageProps>>;
  /** Called for every patch this extension's Rust side forwards. */
  onPatch?: (payload: unknown) => void;
}
