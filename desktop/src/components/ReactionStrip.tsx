import type { ReactionsDto } from '../bindings/ReactionsDto';
import type { Intent } from '../bindings/Intent';

interface Props {
  reactions: ReactionsDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The reaction chips and the react button (task 7.6). Mounted in the reader of the main window and of each message
 * window; until its task draws it, it shows nothing. */
export function ReactionStrip({ reactions, message, send }: Props) {
  void reactions;
  void message;
  void send;
  return null;
}
