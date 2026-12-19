// What a web extension is and what it is given. Nothing here reaches Tauri:
// an extension only ever sees the `host` below.
import type { ComponentType } from 'react';

import type { ExtensionFocusDto } from '../bindings/ExtensionFocusDto';
import type { ExtensionRefusalReason } from '../bindings/ExtensionRefusalReason';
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
  /** Calls `handler` each time the app refuses a request this extension's
   * pages sent (`send`): `too_large` over the app's size cap, `unreadable`
   * when its Rust rules turned it down. The reason is all it says: never
   * which request. Returns the function that stops it. Optional, so a test's
   * own host may leave it out; the app's host always has it. */
  onRefused?(handler: (reason: ExtensionRefusalReason) => void): () => void;
  /** Opens the app's Help at `section`: a bundled topic's id (`overview`,
   * `rules`, … as `HelpTopic` names them) or the id of a section an
   * extension added to the guide (its Rust side's help sections). Any other
   * text opens nothing. Optional, as `onRefused`. */
  openHelp?(section: string): void;
}

/** The host a composer tool's component gets. Its own type, so a host made
 * without it (a test's fake) is still a whole `ExtensionHost`. */
export interface ComposerToolHost extends ExtensionHost {
  /** Runs this extension's composer tool `tool` (its own id, as its Rust side
   * named it) in the composer `composerId`, with `payload` for its rules
   * (`Intent::RunComposerTool`). The composer sends its body first, so the
   * rules read what is on screen. Nothing happens when that composer is not
   * in this window. */
  runComposerTool(composerId: number, tool: string, payload?: unknown): void;
}

export interface ExtensionPageProps {
  host: ExtensionHost;
}

/** A Preferences page also learns what its Rust side asked it to bring
 * forward when the rules opened it (`open_extension_page`): an opaque string
 * of its own, and a number that grows with each opening, so the same focus
 * asked for twice is seen twice. `null` when the person opened the page. */
export interface PreferencesPageProps extends ExtensionPageProps {
  focus: ExtensionFocusDto | null;
}

/** A reader bar learns which message is open and nothing else of it. */
export interface ReaderBarProps extends ExtensionPageProps {
  /** The message in the main window's reader, or `null` with none. */
  messageId: number | null;
}

/** A composer tool's component learns which composer it is in and nothing
 * else of it: never the body. */
export interface ComposerToolProps {
  host: ComposerToolHost;
  composerId: number;
}

/** A front-end extension. Its slots: Preferences pages and groups, overlays,
 * reader bars, composer tools, spaces and patches. */
export interface WebExtension {
  /** The name its Rust side registered under. */
  name: string;
  /** Pages for the Preferences tabs Rust lists, by the tab's `page`. A page
   * that needs no focus may take `ExtensionPageProps` alone. */
  preferencesPages?: Record<string, ComponentType<PreferencesPageProps>>;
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
  /** Mounted in every composer, in the main window and in a composer's own
   * window, so what it shows opens in that composer's window. It draws nothing
   * until told. Patches reach every window and every composer: it acts only
   * on those that name its `composerId`. It is mounted afresh when a composer
   * moves to a window of its own, and patches are not replayed. */
  composerTools?: ComponentType<ComposerToolProps>;
  /** Whole-window areas, by the space id Rust lists (`spaces()`). Rust puts a
   * rail button and a palette entry for each; the component is mounted in
   * place of the mail while its space is shown, and unmounted when it is left.
   * Patches are not replayed, so it asks its Rust side for its state when it
   * mounts. */
  spaces?: Record<string, ComponentType<ExtensionPageProps>>;
  /** Colour pictures for the spaces' rail buttons, by the space id: the URL of
   * an image bundled with the page, square and at least 48 px. A space without
   * one gets the line icon Rust names. */
  spaceArt?: Record<string, string>;
  /** Called for every patch this extension's Rust side forwards. */
  onPatch?: (payload: unknown) => void;
}
