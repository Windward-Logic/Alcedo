// The buttons at the top of a message window (GNOME's message window header):
// Compose, Reply, Reply All, Reply to List and Forward. Rust words them, says
// which can be pressed and what each does; the window only sends the action
// with its own message.
import type { MessageAction } from '../bindings/MessageAction';
import type { MessageButtonDto } from '../bindings/MessageButtonDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';

interface Props {
  buttons: MessageButtonDto[];
  onRun(action: MessageAction): void;
}

export function MessageToolbar({ buttons, onRun }: Props) {
  return (
    <div className="mail-toolbar message-toolbar" role="toolbar" aria-label={t('Message')}>
      {buttons.map((button) => (
        <span key={JSON.stringify(button.action)} className="bar-single">
          <button type="button" className="bar-button" disabled={!button.enabled} onClick={() => onRun(button.action)}>
            <Icon name={button.icon} />
            <span>{button.label}</span>
          </button>
        </span>
      ))}
    </div>
  );
}
