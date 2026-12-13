// GNOME's Contacts pane (`ContentPane::Contacts`): it takes the place of the
// mail, with Back. A stub until 5.9 draws the list, search, filter and the
// editors; Rust gives every word.
import type { ContactsDto } from '../bindings/ContactsDto';
import type { Intent } from '../bindings/Intent';
import type { Screen } from '../state/screen';
import { Icon } from './Icon';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
  /** Sends after the body being written, as the main window does. */
  sendAfterBody(intent: Intent): void;
  runAction(id: string): void;
}

/** How much of the keyboard the address book takes: the pane leaves the
 * app-wide keys working, as a menu does. */
export function contactsKeyScope(contacts: ContactsDto): 'all' | 'app' | 'none' {
  return contacts.pane ? 'app' : 'none';
}

/** Draws nothing while the pane is closed. */
export function ContactsPane({ screen, send }: Props) {
  const pane = screen.contacts.pane;
  if (!pane) return null;
  return (
    <main className="content contacts-pane" aria-labelledby="contacts-title">
      <header className="prefs-header">
        <button
          type="button"
          className="flat-round"
          aria-label={pane.back}
          title={pane.back}
          onClick={() => send({ type: 'Contacts', action: { kind: 'close' } })}
        >
          <Icon name="chevronLeft" />
        </button>
        <h2 id="contacts-title">{pane.title}</h2>
      </header>
    </main>
  );
}
