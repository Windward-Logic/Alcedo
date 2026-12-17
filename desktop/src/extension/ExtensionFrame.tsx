import { useSyncExternalStore } from 'react';

import { MAIL_FRAME_SANDBOX } from '../components/frameSandbox';
import { extensionRegistry } from './registry';
import type { ExtensionHost } from './types';

export interface ExtensionFrameProps {
  /** The host the component was given; it names the extension whose document
   * this is, and no other extension's document can be shown through it. */
  host: ExtensionHost;
  /** The document's id, as its Rust side gave it (`ExtDocument::id`). */
  id: string;
  /** The frame's accessible name. */
  title: string;
}

/** Shows an HTML document of the extension's Rust side in a frame that runs no
 * script and has no same-origin rights, whatever the document holds. The
 * document is served under a policy that loads nothing; a link in it asks for
 * a new window and leaves only through the app's link rules. It draws an empty
 * box until Rust has said where the document is: patches are not replayed, so
 * the component asks its Rust side for the document when it mounts. The frame
 * fills its parent, which gives it its height; the document scrolls inside. */
export function ExtensionFrame({ host, id, title }: ExtensionFrameProps) {
  const url = useSyncExternalStore(
    (listener) => extensionRegistry.onDocuments(listener),
    () => extensionRegistry.documentUrl(host, id),
  );
  if (url === null) return <div className="extension-frame" />;
  // Keyed by address: new bytes are a new address, and the old frame goes.
  return (
    <iframe
      key={url}
      className="extension-frame"
      title={title}
      src={url}
      sandbox={MAIL_FRAME_SANDBOX}
      referrerPolicy="no-referrer"
    />
  );
}
