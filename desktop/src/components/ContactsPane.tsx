// GNOME's Contacts pane (`ContentPane::Contacts`): it takes the place of the
// mail and the folders, with Back. The list, its search and "Show" filter,
// the Groups list and the "Add" rows; a contact editor pushed over the list;
// the delete question. Rust filters, words and checks everything; the page
// keeps only what is being typed.
import { useVirtualizer } from '@tanstack/react-virtual';
import { type KeyboardEvent, useCallback, useLayoutEffect, useRef, useState } from 'react';

import type { ContactRowDto } from '../bindings/ContactRowDto';
import type { ContactsAction } from '../bindings/ContactsAction';
import type { ContactsDto } from '../bindings/ContactsDto';
import type { ContactsPaneDto } from '../bindings/ContactsPaneDto';
import type { Intent } from '../bindings/Intent';
import { useIpc } from '../ipc/context';
import type { Screen } from '../state/screen';
import { ConfirmDialog } from './ConfirmDialog';
import { ContactEditor } from './ContactEditor';
import './ContactsPane.css';
import { MainMenuButton } from './HeaderButtons';
import { Icon } from './Icon';
import { ChoiceRow, useInOrder } from './rows';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
  /** Sends after the body being written, as the main window does. */
  sendAfterBody(intent: Intent): void;
  runAction(id: string): void;
}

/** A row's height: libadwaita's action row with a subtitle. */
const ROW_HEIGHT = 56;

/** How much of the keyboard the address book takes: the pane leaves the
 * app-wide keys working, as a menu does; a question, the sender popover and
 * the add dialog take them all. */
export function contactsKeyScope(contacts: ContactsDto): 'all' | 'app' | 'none' {
  if (contacts.add_sender || contacts.sender || contacts.pane?.question) return 'all';
  return contacts.pane ? 'app' : 'none';
}

/** Draws nothing while the pane is closed. */
export function ContactsPane({ screen, runAction }: Props) {
  const ipc = useIpc();
  const submit = useCallback((intent: Intent) => ipc.intent(intent), [ipc]);
  // What was typed, then Save: in that order.
  const send = useInOrder(submit);
  const pane = screen.contacts.pane;
  if (!pane) return null;
  const act = (action: ContactsAction) => send({ type: 'Contacts', action });
  const { editor, labels, question } = pane;
  const back = () => (editor ? act({ kind: 'close_contact', editor: editor.id }) : act({ kind: 'close' }));
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape' || !editor) return;
    event.preventDefault();
    back();
  };
  return (
    <main className="content contacts-pane" aria-labelledby="contacts-title" onKeyDown={onKeyDown}>
      <header className="contacts-header">
        <button type="button" className="flat-round" aria-label={pane.back} title={pane.back} onClick={back}>
          <Icon name="chevronLeft" />
        </button>
        <h2 id="contacts-title">{pane.title}</h2>
        <span className="contacts-header-end">
          <button
            type="button"
            className="flat-round"
            aria-label={labels.help}
            title={labels.help}
            onClick={() => send({ type: 'OpenHelp', topic: 'contacts' })}
          >
            <Icon name="help" />
          </button>
          {/* Select mode is 5.10's. */}
          <button type="button" className="contacts-select" title={labels.select_tooltip} disabled>
            {labels.select}
          </button>
          {screen.list.header.main_menu.map((button) => (
            <MainMenuButton key={button.action} button={button} onRun={runAction} />
          ))}
        </span>
      </header>
      {editor ? (
        <ContactEditor key={`${editor.id}-${editor.revision}`} editor={editor} send={send} />
      ) : (
        <ContactList key={pane.id} pane={pane} act={act} />
      )}
      {question && (
        <ConfirmDialog
          key={question.id}
          confirm={question}
          onAnswer={(accept) => act({ kind: 'answer_question', question: question.id, accept })}
        />
      )}
    </main>
  );
}

function ContactList({ pane, act }: { pane: ContactsPaneDto; act(action: ContactsAction): void }) {
  const { labels } = pane;
  const [query, setQuery] = useState(pane.query);
  const body = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [listTop, setListTop] = useState(0);
  useLayoutEffect(() => {
    setListTop(list.current?.offsetTop ?? 0);
  }, [pane.rows.length, pane.empty]);
  // TanStack Virtual hands out fresh functions each render by design.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: pane.rows.length,
    getScrollElement: () => body.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 6,
    scrollMargin: listTop,
  });
  const items = virtualizer.getVirtualItems();
  return (
    <div className="contacts-body" ref={body}>
      <div className="contacts-page">
        <div className="search-field contacts-search">
          <Icon name="search" />
          <input
            type="text"
            aria-label={labels.search}
            placeholder={labels.search}
            spellCheck={false}
            autoComplete="off"
            maxLength={1000}
            value={query}
            // GNOME's list opens with the keyboard in its search field.
            autoFocus
            onChange={(event) => {
              setQuery(event.target.value);
              act({ kind: 'search', query: event.target.value });
            }}
          />
        </div>
        <div className="boxed-list">
          <ChoiceRow
            title={labels.show}
            value={String(pane.filter)}
            options={pane.filters.map((option, index) => ({ value: String(index), label: option.label }))}
            onChoose={(index) => {
              const chosen = pane.filters[Number(index)];
              if (chosen) act({ kind: 'filter', filter: chosen.filter });
            }}
          />
        </div>
        <section className="prefs-group" aria-labelledby="contacts-list-title">
          <h3 className="prefs-group-title" id="contacts-list-title">
            {labels.contacts}
          </h3>
          {pane.empty && <p className="prefs-group-detail">{pane.empty}</p>}
          {pane.rows.length > 0 && (
            <div
              className="boxed-list contacts-list"
              ref={list}
              role="list"
              aria-labelledby="contacts-list-title"
              style={{ height: virtualizer.getTotalSize() }}
            >
              {items.map((item) => {
                const row = pane.rows[item.index];
                if (!row) return null;
                return (
                  <ContactRow
                    key={row.id}
                    row={row}
                    deleteLabel={labels.delete_contact}
                    top={item.start - listTop}
                    isFirst={item.index === 0}
                    isLast={item.index === pane.rows.length - 1}
                    act={act}
                  />
                );
              })}
            </div>
          )}
        </section>
        {pane.groups.length > 0 && (
          <section className="prefs-group" aria-labelledby="contacts-groups-title">
            <h3 className="prefs-group-title" id="contacts-groups-title">
              {labels.groups}
            </h3>
            {/* Opening a group is 5.10's. */}
            <ul className="boxed-list contacts-groups">
              {pane.groups.map((group) => (
                <li key={group.id} className="action-row">
                  <span className="row-text">
                    <span className="row-title">{group.name}</span>
                    <span className="row-detail">{group.subtitle}</span>
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}
        <section className="prefs-group" aria-labelledby="contacts-add-title">
          <h3 className="prefs-group-title" id="contacts-add-title">
            {labels.add}
          </h3>
          <div className="boxed-list">
            <button type="button" className="action-row" onClick={() => act({ kind: 'open_contact', contact: null })}>
              <Icon name="add" />
              <span className="row-title">{labels.add_contact}</span>
            </button>
            {/* The group editor is 5.10's. */}
            <button type="button" className="action-row" disabled>
              <Icon name="add" />
              <span className="row-title">{labels.add_group}</span>
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}

function ContactRow({
  row,
  deleteLabel,
  top,
  isFirst,
  isLast,
  act,
}: {
  row: ContactRowDto;
  deleteLabel: string;
  top: number;
  isFirst: boolean;
  isLast: boolean;
  act(action: ContactsAction): void;
}) {
  return (
    <div
      className={'contact-row' + (isFirst ? ' first' : '') + (isLast ? ' last' : '')}
      role="listitem"
      style={{ transform: `translateY(${top}px)` }}
    >
      <button type="button" className="contact-open" onClick={() => act({ kind: 'open_contact', contact: row.id })}>
        <span className="contact-avatar" data-colour={row.colour} aria-hidden="true">
          {row.initials}
        </span>
        <span className="row-text">
          <span className="row-title">{row.title}</span>
          <span className="row-detail">{row.subtitle}</span>
        </span>
      </button>
      <button
        type="button"
        className="flat-round contact-delete"
        aria-label={`${deleteLabel}: ${row.title}`}
        title={deleteLabel}
        onClick={() => act({ kind: 'delete_contacts', contacts: [row.id] })}
      >
        <Icon name="trash" />
      </button>
    </div>
  );
}
