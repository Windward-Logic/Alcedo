import type { CodeBoxDto } from '../bindings/CodeBoxDto';
import type { Intent } from '../bindings/Intent';

interface Props {
  code: CodeBoxDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The verification-code box (task 7.6). Mounted in the reader of the main window and of each message
 * window; until its task draws it, it shows nothing. */
export function OtpBanner({ code, message, send }: Props) {
  void code;
  void message;
  void send;
  return null;
}
