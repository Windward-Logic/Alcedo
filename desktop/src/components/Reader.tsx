import type { ReactNode } from 'react';

import type { AddressDto } from '../bindings/AddressDto';
import type { ReaderDto } from '../bindings/ReaderDto';
import { t } from '../i18n/t';
import { readerDateLabel } from '../state/dates';
import { Icon } from './Icon';
import { RemoteImagesBanner } from './RemoteImagesBanner';

interface Props {
  reader: ReaderDto | null;
  /** Shown instead of a message when several rows are selected. */
  placeholder?: string | null;
  /** The buttons above the message. */
  toolbar?: ReactNode;
  onLoadRemoteImages(id: number): void;
  onAlwaysLoadFrom(emails: string[]): void;
}

/** Exactly these sandbox flags: links may ask for a new window (which Rust
 * turns into "open in the browser"); no scripts, same-origin, forms or top
 * navigation. */
export const MAIL_FRAME_SANDBOX = 'allow-popups allow-popups-to-escape-sandbox';

export function Reader({ reader, placeholder, toolbar, onLoadRemoteImages, onAlwaysLoadFrom }: Props) {
  if (!reader) {
    return (
      <section className="reader empty" aria-label={t('Message')}>
        {toolbar}
        <div className="reader-nothing">
          {placeholder ? <p className="reader-placeholder">{placeholder}</p> : <p>{t('No message selected')}</p>}
        </div>
      </section>
    );
  }
  return (
    <section className="reader" aria-label={t('Message')}>
      {toolbar}
      <header className="reader-header">
        <div className="reader-heading">
          <h1 className="reader-subject">{reader.subject || t('(no subject)')}</h1>
          <Addresses label={t('From:')} addresses={reader.from} />
          <Addresses label={t('To:')} addresses={reader.to} />
          {reader.cc.length > 0 && <Addresses label={t('Cc:')} addresses={reader.cc} />}
        </div>
        <div className="reader-meta">
          <time dateTime={new Date(reader.date.utc_ms).toISOString()}>{readerDateLabel(reader.date)}</time>
          <button type="button" className="link-button" disabled title={t('Coming soon')}>
            {t('Unsubscribe')}
          </button>
        </div>
      </header>
      {(reader.attachments.length > 0 || reader.attachments_pending) && (
        <ul className="attachments" aria-label={t('Attachments')}>
          {reader.attachments.map((attachment) => (
            <li key={attachment.sha256 + attachment.name} className="attachment">
              <Icon name="file" />
              <span className="attachment-text">
                <span className="attachment-name">{attachment.name}</span>
                <span className="attachment-detail">
                  {attachment.mime} · {attachment.size_label}
                </span>
              </span>
            </li>
          ))}
          {reader.attachments_pending && <li className="attachment pending">{t('Attachment')} …</li>}
        </ul>
      )}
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

function Addresses({ label, addresses }: { label: string; addresses: AddressDto[] }) {
  if (addresses.length === 0) return null;
  return (
    <div className="addresses">
      <span className="address-label">{label}</span>
      {addresses.map((address) => (
        <span key={address.email + address.display} className="address-chip" title={address.email}>
          {address.display}
        </span>
      ))}
    </div>
  );
}
