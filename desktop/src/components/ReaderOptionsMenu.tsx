import type { ReaderOptionDto } from '../bindings/ReaderOptionDto';
import type { Intent } from '../bindings/Intent';

interface Props {
  options: ReaderOptionDto[];
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The ⋮ "Message Options" menu (task 7.7). Mounted in the reader of the main window and of each message
 * window; until its task draws it, it shows nothing. */
export function ReaderOptionsMenu({ options, message, send }: Props) {
  void options;
  void message;
  void send;
  return null;
}
