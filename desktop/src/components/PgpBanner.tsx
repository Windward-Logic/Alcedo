import type { PgpBannerDto } from '../bindings/PgpBannerDto';
import type { Intent } from '../bindings/Intent';

interface Props {
  banner: PgpBannerDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The OpenPGP banner under the header (task 7.5). Mounted in the reader of the main window and of each message
 * window; until its task draws it, it shows nothing. */
export function PgpBanner({ banner, message, send }: Props) {
  void banner;
  void message;
  void send;
  return null;
}
