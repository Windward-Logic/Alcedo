import type { ExtensionRefusalReason } from '../bindings/ExtensionRefusalReason';
import type { Intent } from '../bindings/Intent';
import { currentLanguage, fillValues } from '../i18n/t';
import type { ComposerToolHost, ExtensionCatalogues, Translate } from './types';

/** What the registry lends one extension's host: no more than this. */
export interface HostPorts {
  sendIntent(intent: Intent): void;
  subscribe(extension: string, handler: (payload: unknown) => void): () => void;
  onRefused(extension: string, handler: (reason: ExtensionRefusalReason) => void): () => void;
  toast(text: string): void;
  /** Runs `tool` (`ext:<extension>:<id>`) in the composer `composerId` of this
   * window, after its body. */
  runComposerTool(composerId: number, tool: string, payload: unknown): void;
}

function makeTranslate(catalogues: ExtensionCatalogues): Translate {
  return (text, values) => {
    const catalogue = catalogues[currentLanguage()];
    // Own keys only, as the app's own `t` does.
    const found = catalogue && Object.hasOwn(catalogue, text) ? (catalogue[text] as string) : text;
    return fillValues(found, values);
  };
}

export function createHost(extension: string, ports: HostPorts): ComposerToolHost {
  return {
    send: (payload) => ports.sendIntent({ type: 'Extension', extension, payload }),
    subscribe: (handler) => ports.subscribe(extension, handler),
    onRefused: (handler) => ports.onRefused(extension, handler),
    t: makeTranslate,
    toast: (text) => ports.toast(text),
    openView: (id) => ports.sendIntent({ type: 'SelectView', view: { kind: 'extension', id } }),
    // The app checks the id against the sections its help page has.
    openHelp: (section) => ports.sendIntent({ type: 'OpenHelpSection', section }),
    // Its own tools only: the name is this extension's.
    runComposerTool: (composerId, tool, payload = null) =>
      ports.runComposerTool(composerId, `ext:${extension}:${tool}`, payload),
  };
}
