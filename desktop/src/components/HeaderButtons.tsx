// The buttons at the top of the window: the main menu, and the ones for
// writing mail. Rust says what they are and whether they can be pressed.
import type { ReactNode } from 'react';

import type { HeaderButtonDto } from '../bindings/HeaderButtonDto';
import { t } from '../i18n/t';
import { ActionIconButton } from './ActionIconButton';
import type { Point } from './ContextMenu';
import { Icon } from './Icon';

/** Marks the button the main menu opens under. */
export const MENU_BUTTON_ATTRIBUTE = 'data-menu-button';

interface Props {
  button: HeaderButtonDto;
  onRun(action: string): void;
}

export function MainMenuButton({ button, onRun }: Props) {
  return (
    <button
      type="button"
      className="bar-button icon-only"
      {...{ [MENU_BUTTON_ATTRIBUTE]: true }}
      aria-label={button.label}
      aria-haspopup="menu"
      title={button.tooltip}
      disabled={!button.enabled}
      onClick={() => onRun(button.action)}
    >
      <Icon name={button.icon} />
    </button>
  );
}

interface ListHeaderStartProps {
  /** The main menu's button, here only while the folder pane is hidden. */
  menuButton: ReactNode;
  foldersShown: boolean;
  onShowFolders(shown: boolean): void;
  /** Sync Folder. */
  buttons: HeaderButtonDto[];
  /** Mail is being fetched: the button's arrow turns. */
  syncing: boolean;
  onRun(action: string): void;
}

/** The buttons left of the search field, as in GNOME's list header. */
export function ListHeaderStart({ menuButton, foldersShown, onShowFolders, buttons, syncing, onRun }: ListHeaderStartProps) {
  const label = foldersShown ? t('Hide Folders') : t('Show Folders');
  return (
    <>
      {!foldersShown && menuButton}
      <button
        type="button"
        className="bar-button icon-only"
        aria-label={label}
        aria-expanded={foldersShown}
        title={label}
        onClick={() => onShowFolders(!foldersShown)}
      >
        <Icon name="sidebar" />
      </button>
      {buttons.map((button) => (
        <ActionIconButton key={button.action} button={button} className={syncing ? 'syncing' : ''} onRun={onRun} />
      ))}
    </>
  );
}

/** GNOME's View Options button. Rust says what is in its menu. */
export function ViewOptionsButton({ onOpen }: { onOpen(at: Point): void }) {
  const label = t('View Options');
  return (
    <button
      type="button"
      className="bar-button icon-only"
      aria-label={label}
      aria-haspopup="menu"
      title={label}
      onClick={(event) => onOpen(below(event.currentTarget))}
    >
      <Icon name="more" />
    </button>
  );
}

/** Where the menu of a button opens. */
function below(button: HTMLElement): Point {
  const box = button.getBoundingClientRect();
  return { x: box.left, y: box.bottom };
}

interface ToolbarProps {
  label: string;
  buttons: HeaderButtonDto[];
  onRun(action: string): void;
  /** The arrow beside a button that has a menu was pressed. */
  onOpenMenu(action: string, at: Point): void;
}

export function MailToolbar({ label, buttons, onRun, onOpenMenu }: ToolbarProps) {
  return (
    <div className="mail-toolbar" role="toolbar" aria-label={label}>
      {buttons.map((button) => (
        <span key={button.action} className={button.menu_label ? 'bar-split' : 'bar-single'}>
          <button
            type="button"
            className="bar-button"
            title={button.tooltip}
            disabled={!button.enabled}
            onClick={() => onRun(button.action)}
          >
            <Icon name={button.icon} />
            <span>{button.label}</span>
          </button>
          {button.menu_label && (
            <button
              type="button"
              className="bar-button bar-arrow"
              aria-label={button.menu_label}
              aria-haspopup="menu"
              title={button.menu_label}
              disabled={!button.enabled}
              onClick={(event) => onOpenMenu(button.action, below(event.currentTarget))}
            >
              <Icon name="chevronDown" />
            </button>
          )}
        </span>
      ))}
    </div>
  );
}
