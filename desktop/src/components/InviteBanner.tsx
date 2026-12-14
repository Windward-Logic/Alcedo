import type { InviteBannerDto } from '../bindings/InviteBannerDto';
import type { Intent } from '../bindings/Intent';

interface Props {
  invite: InviteBannerDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The meeting-invite banner (task 7.7). Mounted in the reader of the main window and of each message
 * window; until its task draws it, it shows nothing. */
export function InviteBanner({ invite, message, send }: Props) {
  void invite;
  void message;
  void send;
  return null;
}
