import { type KeyboardEvent, useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';

import type { PgpDetailsDto } from '../bindings/PgpDetailsDto';

interface Props {
  details: PgpDetailsDto;
  onClose(): void;
}

/** GNOME's "OpenPGP Details" alert (92): verdict, signer and fingerprint as
 * selectable property rows, and Close. The words are from Rust. The signer
 * comes from the key, so it is drawn as text only. */
export function PgpDetailsDialog({ details, onClose }: Props) {
  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    close.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  // Escape closes; Tab has only the one button to stop on.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    } else if (event.key === 'Tab') {
      event.preventDefault();
    }
  };
  const rows: { label: string; value: string; mono?: boolean }[] = [
    { label: details.verdict_label, value: details.verdict },
    { label: details.signer_label, value: details.signer },
    { label: details.fingerprint_label, value: details.fingerprint, mono: true },
  ];
  return createPortal(
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog pgp-details-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="pgp-details-title"
        onKeyDown={onKeyDown}
      >
        <h2 id="pgp-details-title">{details.title}</h2>
        <dl className="boxed-list pgp-details-rows">
          {rows.map((row) => (
            <div key={row.label} className="pgp-details-row">
              <dt>{row.label}</dt>
              <dd className={row.mono ? 'mono' : undefined}>{row.value}</dd>
            </div>
          ))}
        </dl>
        <div className="dialog-buttons">
          <button type="button" ref={close} onClick={onClose}>
            {details.close_label}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
