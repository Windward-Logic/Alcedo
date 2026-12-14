import { type FormEvent, useEffect, useId, useRef, useState } from 'react';

import type { Intent } from '../bindings/Intent';
import type { ReactionsDto } from '../bindings/ReactionsDto';
import { t, tm, translateMarked } from '../i18n/t';
import { Icon } from './Icon';
import './ReaderExtras.css';

interface Props {
  reactions: ReactionsDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The spoken names of the six quick reactions (GNOME's tooltips). */
const EMOJI_NAMES: Record<string, string> = {
  '👍': tm('Thumbs up'),
  '❤️': tm('Heart'),
  '😂': tm('Laugh'),
  '🎉': tm('Celebrate'),
  '😮': tm('Surprised'),
  '😢': tm('Sad'),
};

/** The reaction chips under the header, and the button that opens the picker.
 * Rust groups who reacted, decides whether this message can be reacted to (and
 * why not) and checks what is sent; this draws and sends the emoji chosen. */
export function ReactionStrip({ reactions, message, send }: Props) {
  const { chips, button } = reactions;
  if (chips.length === 0 && !button) return null;
  const mine = new Set(chips.filter((chip) => chip.is_mine).map((chip) => chip.emoji));
  return (
    <div className="reaction-row" aria-label={t('Reactions')} role="group">
      <ul className="reaction-chips">
        {chips.map((chip) => (
          <li key={chip.emoji} className={`reaction-chip${chip.is_mine ? ' mine' : ''}`} title={chip.tooltip}>
            {chip.count === 1 ? chip.emoji : `${chip.emoji} ${chip.count}`}
          </li>
        ))}
      </ul>
      {button && (
        <ReactionPicker
          key={message}
          button={button}
          mine={mine}
          onPick={(emoji) => send({ type: 'Message', id: message, action: { kind: 'react', emoji } })}
        />
      )}
    </div>
  );
}

function ReactionPicker({
  button,
  mine,
  onPick,
}: {
  button: NonNullable<ReactionsDto['button']>;
  mine: Set<string>;
  onPick(emoji: string): void;
}) {
  const [open, setOpen] = useState(false);
  /** "More reactions…" shows a field the system's emoji picker types into. */
  const [typing, setTyping] = useState(false);
  const [typed, setTyped] = useState('');
  const field = useRef<HTMLInputElement>(null);
  const reasonId = useId();
  /** Rust's reason when the button is off. The button stays focusable
   * (aria-disabled, not disabled) so a keyboard or screen-reader user lands on
   * it and hears the reason; a disabled button takes no focus. */
  const reason = button.is_enabled ? null : (button.tooltip ?? null);

  const close = () => {
    setOpen(false);
    setTyping(false);
    setTyped('');
  };
  useEffect(() => {
    if (typing) field.current?.focus();
  }, [typing]);
  // Escape closes the picker wherever the keyboard is.
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      setOpen(false);
      setTyping(false);
      setTyped('');
    };
    document.addEventListener('keydown', onKey, true);
    return () => document.removeEventListener('keydown', onKey, true);
  }, [open]);

  const pick = (emoji: string) => {
    close();
    onPick(emoji);
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const emoji = typed.trim();
    if (emoji) pick(emoji);
  };
  return (
    <div className="reaction-picker-anchor">
      <button
        type="button"
        className="reaction-add"
        aria-label={button.label}
        aria-haspopup="true"
        aria-expanded={open}
        title={button.tooltip ?? button.label}
        aria-disabled={button.is_enabled ? undefined : true}
        aria-describedby={reason ? reasonId : undefined}
        onClick={() => {
          if (!button.is_enabled) return;
          if (open) close();
          else setOpen(true);
        }}
      >
        <Icon name="smile" />
      </button>
      {reason && (
        <span id={reasonId} className="reaction-reason">
          {reason}
        </span>
      )}
      {open && (
        <>
          <div className="reaction-dismiss" onClick={close} />
          <div
            className="reaction-picker"
            role="group"
            aria-label={button.label}
          >
            {button.emoji.map((emoji) => {
              const done = mine.has(emoji);
              const name = EMOJI_NAMES[emoji];
              return (
                <button
                  key={emoji}
                  type="button"
                  className="reaction-emoji"
                  disabled={done}
                  title={done ? t('You already reacted with {emoji}', { emoji }) : name ? translateMarked(name) : undefined}
                  aria-label={name ? translateMarked(name) : emoji}
                  onClick={() => pick(emoji)}
                >
                  {emoji}
                </button>
              );
            })}
            {typing ? (
              <form className="reaction-more-form" onSubmit={submit}>
                <input
                  ref={field}
                  type="text"
                  aria-label={button.more_label}
                  value={typed}
                  maxLength={16}
                  onChange={(event) => setTyped(event.target.value)}
                />
                <button type="submit" className="reaction-send" disabled={typed.trim() === ''}>
                  {t('Send')}
                </button>
              </form>
            ) : (
              <button type="button" className="reaction-more" onClick={() => setTyping(true)}>
                {button.more_label}
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
}
