import type { Intent } from '../bindings/Intent';
import type { UnsubscribeDto } from '../bindings/UnsubscribeDto';

interface Props {
  unsubscribe: UnsubscribeDto;
  message: number;
  send(intent: Intent): void;
}

/** The header's Unsubscribe button. Rust says whether the message offers a way
 * out, and whether one is under way or done; pressing it only asks Rust, which
 * puts the question on screen. */
export function UnsubscribeButton({ unsubscribe, message, send }: Props) {
  if (unsubscribe.state === 'unavailable') return null;
  return (
    <button
      type="button"
      className="link-button"
      disabled={unsubscribe.state !== 'available'}
      onClick={() => send({ type: 'Message', id: message, action: { kind: 'unsubscribe' } })}
    >
      {unsubscribe.label}
    </button>
  );
}
