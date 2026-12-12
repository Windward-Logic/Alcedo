// The buttons at the top of the window: the main menu, and the ones for
// writing mail. Rust says what they are and whether they can be pressed.
import type { HeaderButtonDto } from '../bindings/HeaderButtonDto';
import { t } from '../i18n/t';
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
        <span key={button.action} className={button.has_menu ? 'bar-split' : 'bar-single'}>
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
          {button.has_menu && (
            <button
              type="button"
              className="bar-button bar-arrow"
              aria-label={t('More reply options')}
              aria-haspopup="menu"
              title={t('More reply options')}
              disabled={!button.enabled}
              onClick={(event) => {
                const box = event.currentTarget.getBoundingClientRect();
                onOpenMenu(button.action, { x: box.left, y: box.bottom });
              }}
            >
              <Icon name="chevronDown" />
            </button>
          )}
        </span>
      ))}
    </div>
  );
}
