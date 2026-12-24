import composeArt from '../assets/rail/alcedo-compose.png';
import contactsArt from '../assets/rail/alcedo-contacts.png';
import mailArt from '../assets/rail/alcedo-mail.png';
import type { SpaceDto } from '../bindings/SpaceDto';
import { extensionRegistry } from '../extension/registry';
import { t } from '../i18n/t';
import { Icon } from './Icon';

/** A rail button's colour picture. The button carries the name. */
function RailArt({ src }: { src: string }) {
  return <img className="rail-art" src={src} alt="" draggable={false} />;
}

/** The picture its extension gives the space, or else the line icon Rust names. */
function SpaceIcon({ space }: { space: SpaceDto }) {
  const art = extensionRegistry.spaceArtOf(space.extension, space.space);
  return art === null ? <Icon name={space.icon} /> : <RailArt src={art} />;
}

/** Far-left strip: Compose, then the spaces: Mail, Contacts and the
 * extensions' own (none without an extension). */
// eslint-disable-next-line max-lines-per-function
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
        <RailArt src={composeArt} />
      </button>
      <button
        type="button"
        className={'rail-button' + (mailShown ? ' active' : '')}
        aria-current={mailShown ? 'page' : undefined}
        aria-label={t('Mail')}
        title={t('Mail')}
        onClick={() => onRun('app.show-mail')}
      >
        <RailArt src={mailArt} />
      </button>
      <button
        type="button"
        className={'rail-button' + (contactsOpen ? ' active' : '')}
        aria-current={contactsOpen ? 'page' : undefined}
        aria-label={t('Contacts')}
        title={t('Contacts')}
        onClick={() => onRun('app.contacts')}
      >
        <RailArt src={contactsArt} />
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
            <SpaceIcon space={space} />
          </button>
        );
      })}
    </nav>
  );
}
