import { type ReactNode, useState } from 'react';

import type { AddressDto } from '../bindings/AddressDto';
import type { Intent } from '../bindings/Intent';
import type { ReaderDto } from '../bindings/ReaderDto';
import type { SenderPopoverDto } from '../bindings/SenderPopoverDto';
import { t } from '../i18n/t';
import { readerDateLabel } from '../state/dates';
import { InviteBanner } from './InviteBanner';
import { OtpBanner } from './OtpBanner';
import { PgpBanner } from './PgpBanner';
import { ReactionStrip } from './ReactionStrip';
import { ReaderAttachments } from './ReaderAttachments';
import { ReaderOptionsMenu } from './ReaderOptionsMenu';
import { RemoteImagesBanner } from './RemoteImagesBanner';
import { type Anchor, SenderPopover } from './SenderPopover';
import { UnsubscribeButton } from './UnsubscribeButton';

const NO_SEND = () => {};

interface Props {
  reader: ReaderDto | null;
  /** Shown instead of a message when several rows are selected. */
  placeholder?: string | null;
  /** The buttons above the message. */
  toolbar?: ReactNode;
  /** What extensions put between the buttons and the message. It keeps its
   * place with and without a message, so it stays mounted. */
  bars?: ReactNode;
  onLoadRemoteImages(id: number): void;
  onAlwaysLoadFrom(emails: string[]): void;
  /** The popover of an address, while one is open. */
  senderPopover?: SenderPopoverDto | null;
  /** Sends an address's popover actions; without it the addresses are text. */
  send?(intent: Intent): void;
}

/** Exactly these sandbox flags: links may ask for a new window (which Rust
 * turns into "open in the browser"); no scripts, same-origin, forms or top
 * navigation. */
export const MAIL_FRAME_SANDBOX = 'allow-popups allow-popups-to-escape-sandbox';

export function Reader({
  reader,
  placeholder,
  toolbar,
  bars,
  onLoadRemoteImages,
  onAlwaysLoadFrom,
  senderPopover = null,
  send,
}: Props) {
  const [anchor, setAnchor] = useState<Anchor | null>(null);
  if (!reader) {
    return (
      <section className="reader empty" aria-label={t('Message')}>
        {toolbar}
        {bars}
        <div className="reader-nothing">
          {placeholder ? <p className="reader-placeholder">{placeholder}</p> : <p>{t('No message selected')}</p>}
        </div>
      </section>
    );
  }
  const { extras } = reader;
  const dispatch = send ?? NO_SEND;
  const openSender = (email: string, at: Anchor) => {
    setAnchor(at);
    send?.({ type: 'Contacts', action: { kind: 'open_sender', email } });
  };
  return (
    <section className="reader" aria-label={t('Message')}>
      {toolbar}
      {bars}
      {senderPopover && send && <SenderPopover popover={senderPopover} anchor={anchor} send={send} />}
      <header className="reader-header">
        <div className="reader-heading">
          <h1 className="reader-subject">{reader.subject || t('(no subject)')}</h1>
          <Addresses label={t('From:')} addresses={reader.from} onOpen={send && openSender} />
          <Addresses label={t('To:')} addresses={reader.to} onOpen={send && openSender} />
          {reader.cc.length > 0 && <Addresses label={t('Cc:')} addresses={reader.cc} onOpen={send && openSender} />}
        </div>
        <div className="reader-meta">
          <time dateTime={new Date(reader.date.utc_ms).toISOString()}>{readerDateLabel(reader.date)}</time>
          <UnsubscribeButton unsubscribe={reader.extras.unsubscribe} message={reader.id} send={dispatch} />
          <ReaderOptionsMenu options={reader.extras.options} message={reader.id} send={dispatch} />
        </div>
      </header>
      {/* Keyed by message: an open chip menu must not outlive its message. */}
      <ReaderAttachments key={reader.id} reader={reader} send={send} />
      {extras.pgp && <PgpBanner banner={extras.pgp} message={reader.id} send={dispatch} />}
      {extras.invite && <InviteBanner invite={extras.invite} message={reader.id} send={dispatch} />}
      {extras.code && <OtpBanner code={extras.code} message={reader.id} send={dispatch} />}
      <ReactionStrip reactions={extras.reactions} message={reader.id} send={dispatch} />
      {reader.has_blocked_remote_images && (
        <RemoteImagesBanner
          onLoad={() => onLoadRemoteImages(reader.id)}
          onAlwaysLoad={() => onAlwaysLoadFrom(reader.from.map((address) => address.email))}
        />
      )}
      <div className="mail-body">
        {reader.doc_url ? (
          <iframe
            key={reader.doc_url}
            className="mail-frame"
            title={t('Message body')}
            src={reader.doc_url}
            sandbox={MAIL_FRAME_SANDBOX}
            referrerPolicy="no-referrer"
          />
        ) : (
          <p className="loading">{t('Loading…')}</p>
        )}
      </div>
    </section>
  );
}

function Addresses({
  label,
  addresses,
  onOpen,
}: {
  label: string;
  addresses: AddressDto[];
  /** A click on an address opens its popover. */
  onOpen?(email: string, at: Anchor): void;
}) {
  if (addresses.length === 0) return null;
  return (
    <div className="addresses">
      <span className="address-label">{label}</span>
      {addresses.map((address) =>
        onOpen ? (
          <button
            type="button"
            key={address.email + address.display}
            className="address-chip"
            title={address.email}
            aria-haspopup="dialog"
            onClick={(event) => {
              const box = event.currentTarget.getBoundingClientRect();
              onOpen(address.email, { left: box.left, top: box.top, bottom: box.bottom });
            }}
          >
            {address.display}
          </button>
        ) : (
          <span key={address.email + address.display} className="address-chip" title={address.email}>
            {address.display}
          </span>
        ),
      )}
    </div>
  );
}
