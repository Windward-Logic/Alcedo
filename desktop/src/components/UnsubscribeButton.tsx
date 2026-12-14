import type { Intent } from '../bindings/Intent';
import type { UnsubscribeDto } from '../bindings/UnsubscribeDto';
import { t } from '../i18n/t';

interface Props {
  unsubscribe: UnsubscribeDto;
  message: number;
  send(intent: Intent): void;
}

/** The header's Unsubscribe button. Until task 7.6 builds it, it stays the
 * disabled placeholder it was. */
export function UnsubscribeButton({ unsubscribe, message, send }: Props) {
  void unsubscribe;
  void message;
  void send;
  return (
    <button type="button" className="link-button" disabled title={t('Coming soon')}>
      {t('Unsubscribe')}
    </button>
  );
}
