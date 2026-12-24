// GNOME's group editor (`push_group_editor`): the Name, the members to read
// (they are not edited here, plan decision 13), Save and Delete group. The
// page keeps the name being typed and sends each change; Rust says whether
// Save is on and why a name is refused. Give it `${id}-${revision}` as
// `key`: a save resets the field to what was stored.
import { useEffect, useRef, useState } from 'react';

import type { ContactsAction } from '../bindings/ContactsAction';
import type { GroupEditorDto } from '../bindings/GroupEditorDto';
import type { Intent } from '../bindings/Intent';
import { EntryRow } from './rows';

// eslint-disable-next-line max-lines-per-function
export function GroupEditor({ editor, send }: { editor: GroupEditorDto; send(intent: Intent): void }) {
  const { labels } = editor;
  const [name, setName] = useState(editor.name);
  const first = useRef<HTMLInputElement>(null);
  // GNOME's editor opens with the name selected.
  useEffect(() => {
    first.current?.focus();
    first.current?.select();
  }, []);
  const act = (action: ContactsAction) => send({ type: 'Contacts', action });
  const stored = editor.group;
  return (
    <div className="contacts-body">
      <form
        className="contacts-page contact-editor group-editor"
        onSubmit={(event) => {
          event.preventDefault();
          if (editor.can_save) act({ kind: 'save_group', editor: editor.id });
        }}
      >
        <div className="boxed-list">
          <EntryRow
            title={labels.name}
            value={name}
            inputRef={first}
            error={editor.message !== null}
            onChange={(value) => {
              setName(value);
              act({ kind: 'edit_group_name', editor: editor.id, name: value });
            }}
          />
        </div>
        {editor.message && (
          <p className="contact-editor-message" role="alert">
            {editor.message}
          </p>
        )}
        {editor.members.length > 0 && (
          <section className="prefs-group" aria-labelledby="group-members-title">
            <h3 className="prefs-group-title" id="group-members-title">
              {labels.members}
            </h3>
            <ul className="boxed-list group-members">
              {editor.members.map((member, index) => (
                // A name can repeat, so the place in the list is part of the key.
                <li key={`${index}-${member}`} className="action-row">
                  <span className="row-title">{member}</span>
                </li>
              ))}
            </ul>
          </section>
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
            onClick={() => act({ kind: 'delete_group', group: stored })}
          >
            {labels.delete}
          </button>
        )}
      </form>
    </div>
  );
}
