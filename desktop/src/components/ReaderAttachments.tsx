// The open message's attachment chips, as GNOME draws them: a tile by file
// type, the name, "TYPE · size", a click to open, a right-click (or the menu
// key, or Shift+F10) for Open / Save to File… / Save All…, and a "Save all"
// button for two files or more. Rust decides everything (which chips are
// ready or risky, their words, whether Save all shows); this draws them and
// sends the intent the person chose.
import { type KeyboardEvent, type MouseEvent, useState } from 'react';

import type { AttachmentAction } from '../bindings/AttachmentAction';
import type { AttachmentDto } from '../bindings/AttachmentDto';
import type { Intent } from '../bindings/Intent';
import type { MenuDto } from '../bindings/MenuDto';
import type { ReaderDto } from '../bindings/ReaderDto';
import { t } from '../i18n/t';
import { ContextMenu, type Point } from './ContextMenu';
import { ATTACHMENT_TINTS, AttachmentGlyph, Icon } from './Icon';
import './ReaderAttachments.css';

interface Props {
  reader: ReaderDto;
  /** Sends the chosen action; without it the chips are only drawn. */
  send?(intent: Intent): void;
}

/** The menu of one chip: which file it names, and where it opens. */
interface OpenMenu {
  sha256: string;
  at: Point;
}

const MENU_ACTIONS = ['open', 'save', 'save_all'] as const;
type MenuAction = (typeof MENU_ACTIONS)[number];

function isMenuAction(action: string): action is MenuAction {
  return (MENU_ACTIONS as readonly string[]).includes(action);
}

function opensMenu(event: KeyboardEvent): boolean {
  return event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10');
}

// eslint-disable-next-line max-lines-per-function
export function ReaderAttachments({ reader, send }: Props) {
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  if (reader.attachments.length === 0 && !reader.attachments_pending) return null;

  const act = (action: AttachmentAction) => send?.({ type: 'Attachment', action });
  const saveAll = () => act({ kind: 'save_all', message: reader.id });
  const run = (action: string, sha256: string) => {
    setMenu(null);
    if (!isMenuAction(action)) return;
    if (action === 'save_all') saveAll();
    else act({ kind: action, message: reader.id, sha256 });
  };

  return (
    <>
      <ul className="attachments" aria-label={t('Attachments')}>
        {reader.attachments.map((attachment) => (
          <li key={attachment.sha256 + attachment.name}>
            <Chip
              attachment={attachment}
              canAct={Boolean(send)}
              onOpen={() => act({ kind: 'open', message: reader.id, sha256: attachment.sha256 })}
              onMenu={(at) => setMenu({ sha256: attachment.sha256, at })}
            />
          </li>
        ))}
        {reader.attachments_pending && (
          <li>
            <button type="button" className="attachment pending" disabled title={t('Attachments are still loading')}>
              <span className="attachment-tile tint-slate">
                <AttachmentGlyph kind="generic" />
              </span>
              <span className="attachment-text">
                <span className="attachment-name">{t('Attachment')}</span>
                <span className="attachment-detail">…</span>
              </span>
            </button>
          </li>
        )}
        {reader.save_all.state !== 'hidden' && (
          <li>
            <button
              type="button"
              className="attachment-save-all"
              disabled={!send || reader.save_all.state === 'loading'}
              title={reader.save_all.tooltip}
              onClick={saveAll}
            >
              <Icon name="download" />
              <span>{t('Save all')}</span>
            </button>
          </li>
        )}
      </ul>
      {menu && (
        <ContextMenu
          menu={chipMenu(reader.save_all.state)}
          at={menu.at}
          onRun={(action) => run(action, menu.sha256)}
          onClose={() => setMenu(null)}
        />
      )}
    </>
  );
}

function chipMenu(saveAll: ReaderDto['save_all']['state']): MenuDto {
  const item = (action: MenuAction, label: string, enabled = true) => ({
    action,
    label,
    enabled,
    checked: null,
    shortcut: null,
    submenu: null,
  });
  const items = [item('open', t('Open')), item('save', t('Save to File…'))];
  if (saveAll !== 'hidden') items.push(item('save_all', t('Save All…'), saveAll === 'ready'));
  return { anchor: 'pointer', sections: [{ title: null, style: 'list', items }], back_label: '' };
}

function Chip({
  attachment,
  canAct,
  onOpen,
  onMenu,
}: {
  attachment: AttachmentDto;
  canAct: boolean;
  onOpen(): void;
  onMenu(at: Point): void;
}) {
  const className = ['attachment', attachment.is_risky ? 'is-risky' : ''].filter(Boolean).join(' ');
  const tint = attachment.is_risky ? 'warning' : ATTACHMENT_TINTS[attachment.kind];
  const atPointer = (event: MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
    // A key-made context menu has no pointer: hang it below the chip.
    const box = event.currentTarget.getBoundingClientRect();
    onMenu(
      event.detail === 0 && event.clientX === 0
        ? { x: box.left, y: box.bottom }
        : { x: event.clientX, y: event.clientY },
    );
  };
  const atChip = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (!opensMenu(event)) return;
    event.preventDefault();
    const box = event.currentTarget.getBoundingClientRect();
    onMenu({ x: box.left, y: box.bottom });
  };
  return (
    <button
      type="button"
      className={className}
      disabled={!canAct || !attachment.is_ready}
      title={attachment.tooltip ?? undefined}
      onClick={onOpen}
      onContextMenu={atPointer}
      onKeyDown={atChip}
    >
      <span className={`attachment-tile tint-${tint}`}>
        {attachment.is_risky ? <Icon name="warning" /> : <AttachmentGlyph kind={attachment.kind} />}
      </span>
      <span className="attachment-text">
        <span className="attachment-name">{attachment.name}</span>
        <span className="attachment-detail">{attachment.details}</span>
      </span>
    </button>
  );
}
