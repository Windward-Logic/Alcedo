import type { Intent } from '../bindings/Intent';
import type { PgpBannerDto } from '../bindings/PgpBannerDto';
import { Icon } from './Icon';
import { PgpDetailsDialog } from './PgpDetailsDialog';
import './ReaderExtras.css';

interface Props {
  banner: PgpBannerDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The OpenPGP banner under the header (GNOME 79, 80, 81): what the check
 * of the message found, or an Autocrypt key its sender offered, with "Use
 * key" and "Show details" when there is something to do. Every word and the
 * warning style come from Rust. Mounted in the reader of the main window and
 * of each message window. */
export function PgpBanner({ banner, message, send }: Props) {
  const act = (kind: 'accept_autocrypt' | 'show_pgp_details' | 'close_pgp_details') =>
    send({ type: 'Message', id: message, action: { kind } });
  return (
    <>
      <div className={`pgp-banner${banner.is_warning ? ' warning' : ''}`} role="group" aria-label={banner.title}>
        <Icon name={banner.is_warning ? 'warning' : 'shield'} />
        <span className="pgp-banner-title">{banner.title}</span>
        {banner.accept_label && (
          <button type="button" className="pgp-banner-accept" onClick={() => act('accept_autocrypt')}>
            {banner.accept_label}
          </button>
        )}
        {banner.details_label && (
          <button type="button" className="pgp-banner-details" onClick={() => act('show_pgp_details')}>
            {banner.details_label}
          </button>
        )}
      </div>
      {banner.details && <PgpDetailsDialog details={banner.details} onClose={() => act('close_pgp_details')} />}
    </>
  );
}
