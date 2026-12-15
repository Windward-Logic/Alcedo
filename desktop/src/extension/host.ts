import type { Intent } from '../bindings/Intent';
import { currentLanguage, fillValues } from '../i18n/t';
import type { ExtensionCatalogues, ExtensionHost, Translate } from './types';

/** What the registry lends one extension's host: no more than this. */
export interface HostPorts {
  sendIntent(intent: Intent): void;
  subscribe(extension: string, handler: (payload: unknown) => void): () => void;
  toast(text: string): void;
}

function makeTranslate(catalogues: ExtensionCatalogues): Translate {
  return (text, values) => {
    const catalogue = catalogues[currentLanguage()];
    // Own keys only, as the app's own `t` does.
    const found = catalogue && Object.hasOwn(catalogue, text) ? (catalogue[text] as string) : text;
    return fillValues(found, values);
  };
}

export function createHost(extension: string, ports: HostPorts): ExtensionHost {
  return {
    send: (payload) => ports.sendIntent({ type: 'Extension', extension, payload }),
    subscribe: (handler) => ports.subscribe(extension, handler),
    t: makeTranslate,
    toast: (text) => ports.toast(text),
    openView: (id) => ports.sendIntent({ type: 'SelectView', view: { kind: 'extension', id } }),
  };
}
