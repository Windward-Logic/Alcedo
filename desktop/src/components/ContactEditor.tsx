// GNOME's contact editor (`push_contact_editor`): Name, Email, Nickname,
// Organization and Notes, "Load remote images", Save, and Delete for a
// stored contact. The page keeps what is typed and sends each change; Rust
// says whether the address parses, whether Save is on and why a save was
// refused. Give it `${id}-${revision}` as `key`: a save resets the fields to
// what was stored.
import { useEffect, useRef, useState } from 'react';

import type { ContactEditorChange } from '../bindings/ContactEditorChange';
import type { ContactEditorDto } from '../bindings/ContactEditorDto';
import type { ContactEditorValues } from '../bindings/ContactEditorValues';
import type { ContactsAction } from '../bindings/ContactsAction';
import type { Intent } from '../bindings/Intent';
import { EntryRow, SwitchRow } from './rows';

// eslint-disable-next-line max-lines-per-function
export function ContactEditor({ editor, send }: { editor: ContactEditorDto; send(intent: Intent): void }) {
  const { labels } = editor;
  const [typed, setTyped] = useState(editor.values);
  const first = useRef<HTMLInputElement>(null);
  // GNOME's editor opens with the name selected.
  useEffect(() => {
    first.current?.focus();
    first.current?.select();
  }, []);
  const act = (action: ContactsAction) => send({ type: 'Contacts', action });
  const type = (field: ContactEditorChange['field'], key: keyof ContactEditorValues) => (value: string) => {
    setTyped((before) => ({ ...before, [key]: value }));
    act({ kind: 'edit_contact', editor: editor.id, change: { field, value } });
  };
  const stored = editor.contact;
  return (
    <div className="contacts-body">
      <form
        className="contacts-page contact-editor"
        onSubmit={(event) => {
          event.preventDefault();
          if (editor.can_save) act({ kind: 'save_contact', editor: editor.id });
        }}
      >
        <div className="boxed-list">
          <EntryRow title={labels.name} value={typed.name} inputRef={first} onChange={type('name', 'name')} />
          <EntryRow title={labels.email} value={typed.email} error={editor.email_error} onChange={type('email', 'email')} />
          <EntryRow title={labels.nickname} value={typed.nickname} onChange={type('nickname', 'nickname')} />
          <EntryRow
            title={labels.organization}
            value={typed.organization}
            onChange={type('organization', 'organization')}
          />
          <EntryRow title={labels.notes} value={typed.notes} onChange={type('notes', 'notes')} />
        </div>
        {editor.message && (
          <p className="contact-editor-message" role="alert">
            {editor.message}
          </p>
        )}
        <div className={'boxed-list' + (editor.remote_images_enabled ? '' : ' contact-switch-off')}>
          <SwitchRow
            title={labels.remote_images}
            detail={labels.remote_images_detail}
            on={editor.remote_images}
            onToggle={(allow) => {
              if (editor.remote_images_enabled) act({ kind: 'set_sender_remote_images', email: typed.email, allow });
            }}
          />
        </div>
        {editor.can_promote && (
          <div className="boxed-list">
            <button
              type="button"
              className="button-row"
              onClick={() => stored !== null && act({ kind: 'promote_contact', contact: stored })}
            >
              {labels.promote}
            </button>
          </div>
        )}
        <div className="boxed-list">
          <button type="submit" className="button-row" disabled={!editor.can_save}>
            {labels.save}
          </button>
        </div>
        {stored !== null && (
          <button
            type="button"
            className="button-row contact-delete-row"
            onClick={() => act({ kind: 'delete_contacts', contacts: [stored] })}
          >
            {labels.delete}
          </button>
        )}
      </form>
    </div>
  );
}
