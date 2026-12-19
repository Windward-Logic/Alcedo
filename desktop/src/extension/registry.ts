// The extensions this page was started with, and who listens to their patches.
import type { ComponentType } from 'react';

import type { ExtensionRefusalReason } from '../bindings/ExtensionRefusalReason';
import type { Intent } from '../bindings/Intent';
import { createHost } from './host';
import type { ComposerToolHost, ComposerToolProps, ExtensionPageProps, ReaderBarProps, WebExtension } from './types';

type Handler = (payload: unknown) => void;
type RefusalHandler = (reason: ExtensionRefusalReason) => void;

/** Runs a composer tool in one composer: its body first, then the tool. */
export type ComposerToolRunner = (tool: string, payload: unknown) => void;

interface Entry {
  extension: WebExtension;
  host: ComposerToolHost;
  subscribers: Set<Handler>;
  /** Who hears that the app refused one of its pages' requests. */
  refusalListeners: Set<RefusalHandler>;
}

interface Registered {
  Component: ComponentType<ExtensionPageProps>;
  host: ComposerToolHost;
}

/** A slot every extension that has it is mounted in. */
interface Mounted<Props> {
  extension: string;
  Component: ComponentType<Props>;
  host: ComposerToolHost;
}

/** How many documents the page remembers for one extension: Rust keeps as
 * many (`DOCUMENTS_PER_EXTENSION_MAX`), the oldest dropped. */
const DOCUMENTS_PER_EXTENSION_MAX = 16;

export class ExtensionRegistry {
  private entries = new Map<string, Entry>();
  /** Where each extension's documents are served now: extension, then
   * document id, oldest first. */
  private documents = new Map<string, Map<string, string>>();
  private documentListeners = new Set<() => void>();
  /** The extension each host the registry made belongs to, so a frame learns
   * its extension without the host carrying more than its methods. */
  private owners = new WeakMap<object, string>();
  private toastListeners = new Set<(text: string) => void>();
  /** The composers mounted in this window, by id. Each sends its tool intents
   * in its own order, after its body; the registry's `sendIntent` could
   * overtake that body. */
  private composers = new Map<number, ComposerToolRunner>();

  /** Replaces what was installed. `sendIntent` is the only way out to Rust. */
  install(extensions: WebExtension[], sendIntent: (intent: Intent) => void): void {
    this.entries = new Map();
    this.documents = new Map();
    for (const extension of extensions) {
      if (this.entries.has(extension.name)) throw new Error(`two web extensions are named ${extension.name}`);
      const host = createHost(extension.name, {
        sendIntent,
        subscribe: (name, handler) => this.subscribe(name, handler),
        onRefused: (name, handler) => this.listenForRefusals(name, handler),
        toast: (text) => this.toastListeners.forEach((listener) => listener(text)),
        runComposerTool: (composerId, tool, payload) => {
          const run = this.composers.get(composerId);
          if (!run) return console.debug('no such composer in this window', composerId);
          run(tool, payload);
        },
      });
      this.entries.set(extension.name, { extension, host, subscribers: new Set(), refusalListeners: new Set() });
      this.owners.set(host, extension.name);
    }
  }

  /** Rust says the document `id` of `extension` is served at `url` now. A name
   * nobody registered is dropped; the page keeps the latest few of each. */
  setDocument(extension: string, id: string, url: string): void {
    if (!this.entries.has(extension)) return;
    const kept = this.documents.get(extension) ?? new Map<string, string>();
    kept.delete(id);
    kept.set(id, url);
    while (kept.size > DOCUMENTS_PER_EXTENSION_MAX) kept.delete(kept.keys().next().value as string);
    this.documents.set(extension, kept);
    this.documentListeners.forEach((listener) => listener());
  }

  /** Where the document `id` of the extension `host` was made for is served,
   * or `null` before Rust said, or for a host this registry did not make. */
  documentUrl(host: object, id: string): string | null {
    const extension = this.owners.get(host);
    return (extension !== undefined && this.documents.get(extension)?.get(id)) || null;
  }

  /** Calls `listener` whenever a document's address changes. */
  onDocuments(listener: () => void): () => void {
    this.documentListeners.add(listener);
    return () => this.documentListeners.delete(listener);
  }

  /** The page an extension registered under `page`, with its host. */
  pageOf(extension: string, page: string): Registered | null {
    return this.named(extension, 'preferencesPages', page);
  }

  /** The Preferences group an extension registered as `group`, with its host. */
  groupOf(extension: string, group: string): Registered | null {
    return this.named(extension, 'preferencesGroups', group);
  }

  /** The component an extension registered for its space `space`, with its host. */
  spaceOf(extension: string, space: string): Registered | null {
    return this.named(extension, 'spaces', space);
  }

  /** The rail picture an extension registered for its space `space`. */
  spaceArtOf(extension: string, space: string): string | null {
    const art = this.entries.get(extension)?.extension.spaceArt;
    return art && Object.hasOwn(art, space) ? (art[space] ?? null) : null;
  }

  /** Every extension's overlay component with its host, in install order. */
  overlays(): Mounted<ExtensionPageProps>[] {
    return [...this.entries.values()].flatMap(({ extension, host }) =>
      extension.overlays ? [{ extension: extension.name, Component: extension.overlays, host }] : [],
    );
  }

  /** Every extension's reader bar with its host, in install order. */
  readerBars(): Mounted<ReaderBarProps>[] {
    return [...this.entries.values()].flatMap(({ extension, host }) =>
      extension.readerBars ? [{ extension: extension.name, Component: extension.readerBars, host }] : [],
    );
  }

  /** Every extension's composer tool component with its host, in install order. */
  composerTools(): Mounted<ComposerToolProps>[] {
    return [...this.entries.values()].flatMap(({ extension, host }) =>
      extension.composerTools ? [{ extension: extension.name, Component: extension.composerTools, host }] : [],
    );
  }

  /** The composer `id` runs tools through `run` until the returned function
   * is called. */
  registerComposer(id: number, run: ComposerToolRunner): () => void {
    this.composers.set(id, run);
    return () => {
      if (this.composers.get(id) === run) this.composers.delete(id);
    };
  }

  private named(extension: string, slot: 'preferencesPages' | 'preferencesGroups' | 'spaces', key: string): Registered | null {
    const entry = this.entries.get(extension);
    const components = entry?.extension[slot];
    if (!entry || !components || !Object.hasOwn(components, key)) return null;
    return { Component: components[key] as ComponentType<ExtensionPageProps>, host: entry.host };
  }

  /** Hands `payload` to the named extension only. A name nobody registered
   * is dropped; a listener that throws does not stop the others. */
  dispatch(extension: string, payload: unknown): void {
    const entry = this.entries.get(extension);
    if (!entry) return;
    for (const handler of [entry.extension.onPatch, ...entry.subscribers]) {
      try {
        handler?.(payload);
      } catch (error: unknown) {
        console.error('web extension handler failed', extension, error);
      }
    }
  }

  /** Tells the named extension's refusal listeners only that the app refused
   * one of its pages' requests, and why. A name nobody registered is dropped;
   * a listener that throws does not stop the others. */
  refused(extension: string, reason: ExtensionRefusalReason): void {
    const entry = this.entries.get(extension);
    if (!entry) return;
    for (const handler of entry.refusalListeners) {
      try {
        handler(reason);
      } catch (error: unknown) {
        console.error('web extension refusal handler failed', extension, error);
      }
    }
  }

  onToast(listener: (text: string) => void): () => void {
    this.toastListeners.add(listener);
    return () => this.toastListeners.delete(listener);
  }

  private listenForRefusals(extension: string, handler: RefusalHandler): () => void {
    const entry = this.entries.get(extension);
    if (!entry) return () => {};
    entry.refusalListeners.add(handler);
    return () => entry.refusalListeners.delete(handler);
  }

  private subscribe(extension: string, handler: Handler): () => void {
    const entry = this.entries.get(extension);
    if (!entry) return () => {};
    entry.subscribers.add(handler);
    return () => entry.subscribers.delete(handler);
  }
}

/** The one registry of this page; `bootstrap` installs into it. */
export const extensionRegistry = new ExtensionRegistry();
