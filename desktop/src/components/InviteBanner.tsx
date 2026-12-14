import type { InviteBannerDto } from '../bindings/InviteBannerDto';
import type { InviteStatus } from '../bindings/InviteStatus';
import type { Intent } from '../bindings/Intent';
import type { MessageAction } from '../bindings/MessageAction';
import { Icon } from './Icon';
import './InviteBanner.css';

interface Props {
  invite: InviteBannerDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The meeting-invite banner (GNOME 83): title, when (with its zone), where, and
 * Accept / Tentative / Decline, or the line that says a reply went and "Change".
 * Every word and the choice of what to show come from Rust; this draws the DTO's
 * plain text (never as HTML) and sends intents. */
export function InviteBanner({ invite, message, send }: Props) {
  const act = (action: MessageAction) => send({ type: 'Message', id: message, action });
  const reply = (status: InviteStatus) => act({ kind: 'invite_reply', status });
  const { answered, add_to_calendar: add } = invite;
  return (
    <div className={`invite-banner${invite.is_cancelled ? ' cancelled' : ''}`} role="group" aria-label={invite.title} aria-busy={invite.is_busy}>
      <span className="invite-icon"><Icon name="calendar" /></span>
      <div className="invite-text">
        <div className="invite-title">{invite.title}</div>
        {invite.when && <div className="invite-line">{invite.when}</div>}
        {invite.location && <div className="invite-line">{invite.location}</div>}
        {answered && <div className="invite-answered">{answered.text}</div>}
      </div>
      {invite.buttons.length > 0 && (
        <div className="invite-actions" role="group">
          {invite.buttons.map((button) => (
            <button
              key={button.status}
              type="button"
              className={`invite-reply ${button.status}${button.is_current ? ' current' : ''}`}
              title={button.tooltip}
              disabled={invite.is_busy}
              onClick={() => reply(button.status)}
            >
              {button.label}
            </button>
          ))}
        </div>
      )}
      {answered && (
        <button type="button" className="invite-change" title={answered.change_tooltip} disabled={invite.is_busy} onClick={() => act({ kind: 'change_invite_reply' })}>
          {answered.change_label}
        </button>
      )}
      {add && (
        <button
          type="button"
          className="invite-add"
          title={add.tooltip}
          disabled={!add.is_enabled || invite.is_busy}
          onClick={() => act({ kind: 'add_to_calendar' })}
        >
          {add.label}
        </button>
      )}
    </div>
  );
}
