import { t } from '../i18n/t';
import { Icon } from './Icon';

/** Far-left strip: Compose, then the two spaces, Mail and Contacts. */
export function AppRail({
  canCompose,
  composeTooltip,
  contactsOpen,
  onRun,
}: {
  canCompose: boolean;
  /** Rust's words with the key in effect ("Compose (Ctrl+N)"). */
  composeTooltip?: string;
  contactsOpen: boolean;
  onRun(action: string): void;
}) {
  return (
    <nav className="rail" aria-label={t('Sections')}>
      <button
        type="button"
        className="rail-button"
        disabled={!canCompose}
        title={composeTooltip ?? t('Compose')}
        aria-label={t('Compose')}
        onClick={() => onRun('app.compose')}
      >
        <Icon name="compose" />
      </button>
      <button
        type="button"
        className={'rail-button' + (contactsOpen ? '' : ' active')}
        aria-current={contactsOpen ? undefined : 'page'}
        aria-label={t('Mail')}
        title={t('Mail')}
        onClick={() => onRun('app.show-mail')}
      >
        <Icon name="mail" />
      </button>
      <button
        type="button"
        className={'rail-button' + (contactsOpen ? ' active' : '')}
        aria-current={contactsOpen ? 'page' : undefined}
        aria-label={t('Contacts')}
        title={t('Contacts')}
        onClick={() => onRun('app.contacts')}
      >
        <Icon name="contacts" />
      </button>
    </nav>
  );
}
