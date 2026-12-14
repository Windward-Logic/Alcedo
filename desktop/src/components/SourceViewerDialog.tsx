import { type KeyboardEvent, useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';

import type { SourceViewerDto } from '../bindings/SourceViewerDto';
import type { MessageAction } from '../bindings/MessageAction';
import { sendIntent, useIpc } from '../ipc/context';
import './SourceViewerDialog.css';

interface Props {
  viewer: SourceViewerDto;
}

/** The "Message Source" dialog (GNOME 86): Close on the left, the title, and
 * "Save to File…" on the right, over the raw text. The text is never read by the
 * page: a frame with every sandbox right off shows Rust's `/raw/` address, which
 * is `text/plain` under `default-src 'none'`, so nothing in a message can run or
 * load. It sends the intents itself (it is mounted without a `send`). */
export function SourceViewerDialog({ viewer }: Props) {
  const ipc = useIpc();
  const close = useRef<HTMLButtonElement>(null);
  const act = (action: MessageAction) => sendIntent(ipc, { type: 'Message', id: viewer.message, action });
  useEffect(() => {
    const before = document.activeElement;
    close.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      act({ kind: 'close_source' });
    }
  };
  return createPortal(
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div className="dialog source-viewer" role="dialog" aria-modal="true" aria-labelledby="source-viewer-title" onKeyDown={onKeyDown}>
        <header className="source-viewer-bar">
          <button type="button" ref={close} onClick={() => act({ kind: 'close_source' })}>
            {viewer.close_label}
          </button>
          <h2 id="source-viewer-title">{viewer.title}</h2>
          <button type="button" className="suggested" disabled={!viewer.can_save} onClick={() => act({ kind: 'save_source' })}>
            {viewer.save_label}
          </button>
        </header>
        {viewer.frame_url && (
          <iframe
            key={viewer.frame_url}
            className="source-frame"
            title={viewer.title}
            src={viewer.frame_url}
            sandbox=""
            referrerPolicy="no-referrer"
          />
        )}
      </div>
    </div>,
    document.body,
  );
}
