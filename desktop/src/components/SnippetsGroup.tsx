// GNOME's Snippets group on the Composing tab (`compose_snippets.rs`): a row
// for each snippet (it opens the editor; the trash button at its end deletes)
// and Add Snippet. The words, the order and the format labels come from Rust.
import type { ReactNode } from 'react';

import type { Intent } from '../bindings/Intent';
import type { SnippetsGroupDto } from '../bindings/SnippetsGroupDto';
import { Icon } from './Icon';
import './SnippetEditor.css';

/** Marks the group, so a jump to a snippet finds it wherever the tab puts it. */
export const SNIPPETS_GROUP_ATTRIBUTE = 'data-snippets-group';

interface Props {
  group: SnippetsGroupDto;
  /** The Preferences window's number. */
  window: number;
  /** The group's "?", drawn by the tab. */
  help: ReactNode;
  send(intent: Intent): void;
}

export function SnippetsGroup({ group, window, help, send }: Props) {
  const act = (action: Extract<Intent, { type: 'Preferences' }>['action']) => send({ type: 'Preferences', id: window, action });
  return (
    <section className="prefs-group" {...{ [SNIPPETS_GROUP_ATTRIBUTE]: '' }}>
      <div className="prefs-group-header">
        <h3 className="prefs-group-title">{group.title}</h3>
        {help}
      </div>
      <p className="prefs-group-detail">{group.description}</p>
      <div className="boxed-list">
        {group.rows.map((row) => (
          <div key={row.snippet} className="snippet-row">
            <button type="button" className="action-row" onClick={() => act({ kind: 'open_snippet', snippet: row.snippet })}>
              <span className="row-text">
                <span className="row-title">{row.name}</span>
                <span className="row-detail">{row.format_label}</span>
              </span>
            </button>
            <button
              type="button"
              className="flat-round"
              aria-label={`${group.delete_label}: ${row.name}`}
              title={group.delete_label}
              onClick={() => act({ kind: 'delete_snippet', snippet: row.snippet })}
            >
              <Icon name="trash" />
            </button>
          </div>
        ))}
        <button type="button" className="action-row snippet-add" onClick={() => act({ kind: 'open_snippet', snippet: null })}>
          <Icon name="add" />
          <span className="row-title">{group.add_label}</span>
        </button>
      </div>
    </section>
  );
}
