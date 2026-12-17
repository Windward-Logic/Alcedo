import type { SpaceDto } from '../bindings/SpaceDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';

/** Far-left strip: Compose, then the spaces: Mail, Contacts and the
 * extensions' own (none without an extension). */
export function AppRail({
  canCompose,
  composeTooltip,
  contactsOpen,
  spaces,
  shownSpace,
  onRun,
}: {
  canCompose: boolean;
  /** Rust's words with the key in effect ("Compose (Ctrl+N)"). */
  composeTooltip?: string;
  contactsOpen: boolean;
  /** The extensions' spaces, in Rust's order. */
  spaces: SpaceDto[];
  /** The `action` of the extension space on screen, if one is. */
  shownSpace: string | null;
  onRun(action: string): void;
}) {
  const mailShown = !contactsOpen && shownSpace === null;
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
        className={'rail-button' + (mailShown ? ' active' : '')}
        aria-current={mailShown ? 'page' : undefined}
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
      {spaces.map((space) => {
        const shown = space.action === shownSpace;
        return (
          <button
            key={space.action}
            type="button"
            className={'rail-button' + (shown ? ' active' : '')}
            aria-current={shown ? 'page' : undefined}
            aria-label={space.title}
            title={space.title}
            onClick={() => onRun(space.action)}
          >
            <Icon name={space.icon} />
          </button>
        );
      })}
    </nav>
  );
}
