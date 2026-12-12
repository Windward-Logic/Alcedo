import { t } from '../i18n/t';
import { Icon } from './Icon';

/** Far-left strip. Mail is the only screen in this phase. */
export function AppRail({ canCompose, onCompose }: { canCompose: boolean; onCompose(): void }) {
  const comingSoon = t('Coming soon');
  return (
    <nav className="rail" aria-label={t('Sections')}>
      <button
        type="button"
        className="rail-button"
        disabled={!canCompose}
        title={t('Compose')}
        aria-label={t('Compose')}
        onClick={onCompose}
      >
        <Icon name="compose" />
      </button>
      <button type="button" className="rail-button active" aria-current="page" aria-label={t('Mail')}>
        <Icon name="mail" />
      </button>
      <button type="button" className="rail-button" disabled title={comingSoon} aria-label={t('Contacts')}>
        <Icon name="contacts" />
      </button>
    </nav>
  );
}
