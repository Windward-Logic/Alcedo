// The message being written, in the reader's place. Rust owns what it is (its
// account, whether it may be discarded); this screen holds what is being typed
// and tells Rust: a header field on each change, the body when typing pauses.
import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from 'react';

import type { BodyFormat } from '../bindings/BodyFormat';
import type { ComposerChange } from '../bindings/ComposerChange';
import type { ComposerDto } from '../bindings/ComposerDto';
import type { Intent } from '../bindings/Intent';
import { t } from '../i18n/t';
import { Icon } from './Icon';

/** The pause after which the body goes to Rust, as GNOME saves its drafts. */
export const BODY_PAUSE_MS = 200;

interface Props {
  composer: ComposerDto;
  /** The body's text size in pixels. */
  fontPx: number;
  submit(intent: Intent): Promise<void>;
}

type TextField = 'to' | 'cc' | 'bcc' | 'subject' | 'from';

/** Sends one intent after the other, so a Discard cannot overtake the text
 * written just before it. */
function useInOrder(submit: Props['submit']): (intent: Intent) => void {
  const last = useRef(Promise.resolve());
  return useCallback(
    (intent: Intent) => {
      last.current = last.current
        .then(() => submit(intent))
        .catch((error: unknown) => console.debug('intent refused', intent.type, error));
    },
    [submit],
  );
}

/** The header fields as typed. Rust rewrites From and To now and then (another
 * account, "Compose to …"), and says so with a new `revision`. */
function useFields(composer: ComposerDto) {
  const [fields, setFields] = useState({
    to: composer.to,
    cc: composer.cc,
    bcc: composer.bcc,
    subject: composer.subject,
    from: composer.from,
  });
  const [revision, setRevision] = useState(composer.revision);
  if (composer.revision !== revision) {
    setRevision(composer.revision);
    setFields((typed) => ({ ...typed, from: composer.from, to: composer.to }));
  }
  const setField = (field: TextField, value: string) => setFields((typed) => ({ ...typed, [field]: value }));
  return [fields, setField] as const;
}

/** The body as typed, sent after a pause and whenever `flush` is called. */
function useBody(composer: ComposerDto, send: (intent: Intent) => void) {
  const [body, setBody] = useState(composer.body);
  const unsent = useRef<{ body: string; format: BodyFormat } | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const flush = useCallback(() => {
    window.clearTimeout(timer.current);
    if (!unsent.current) return;
    send({ type: 'ComposerBody', id: composer.id, ...unsent.current });
    unsent.current = null;
  }, [composer.id, send]);
  const type = (text: string) => {
    setBody(text);
    unsent.current = { body: text, format: composer.format };
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(flush, BODY_PAUSE_MS);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  return { body, type, flush };
}

export function Composer({ composer, fontPx, submit }: Props) {
  const send = useInOrder(submit);
  const [fields, setField] = useFields(composer);
  const { body, type, flush } = useBody(composer, send);
  const [showCc, setShowCc] = useState(composer.cc !== '');
  const [showBcc, setShowBcc] = useState(composer.bcc !== '');
  const to = useRef<HTMLInputElement>(null);
  const { id, is_shown: isShown } = composer;

  const change = (edit: ComposerChange) => send({ type: 'ComposerEdit', id, change: edit });
  const typeIn = (field: TextField, value: string) => {
    setField(field, value);
    change({ field, value });
  };
  const discard = () => {
    flush();
    send({ type: 'Discard', id });
  };

  // Compose puts the keyboard in To, each time it is asked for.
  useEffect(() => {
    to.current?.focus();
  }, [composer.focus_request]);
  // Hidden behind a mail, the text must be with Rust.
  useEffect(() => {
    if (!isShown) flush();
  }, [isShown, flush]);

  // Escape discards while the keyboard is in the composer; the From list and
  // a dialog keep their own.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || event.nativeEvent.defaultPrevented) return;
    event.preventDefault();
    discard();
  };

  const field = (name: Exclude<TextField, 'from'>, label: string, ref?: typeof to) => (
    <label className="composer-field">
      <span className="composer-label">{label}</span>
      <input
        ref={ref}
        value={fields[name]}
        placeholder={name === 'subject' ? undefined : t('Name or email')}
        spellCheck={name === 'subject'}
        onChange={(event) => typeIn(name, event.target.value)}
      />
    </label>
  );

  // Focusable, so a click between the fields keeps Escape working.
  return (
    <section tabIndex={-1} className="composer" aria-label={t('Compose')} hidden={!isShown} onKeyDown={onKeyDown}>
      <header className="composer-header">
        <button
          type="button"
          className="composer-button"
          aria-label={t('Discard Draft')}
          title={t('Discard Draft (Esc)')}
          onClick={discard}
        >
          <Icon name="trash" />
        </button>
        <h2 className="composer-title">{t('Compose')}</h2>
        <Toggle label={t('Cc')} on={showCc} showTitle={t('Show Cc')} hideTitle={t('Hide Cc')} onToggle={setShowCc} />
        <Toggle label={t('Bcc')} on={showBcc} showTitle={t('Show Bcc')} hideTitle={t('Hide Bcc')} onToggle={setShowBcc} />
        <button type="button" className="composer-button" disabled title={t('Coming soon')} aria-label={t('Open in New Window')}>
          <Icon name="newWindow" />
        </button>
        <button type="button" className="composer-send" disabled title={t('Coming soon')}>
          <Icon name="send" />
          {t('Send')}
        </button>
      </header>
      <div className="composer-fields">
        <label className="composer-field composer-account">
          <span className="composer-label">{t('Account')}</span>
          <select
            value={composer.account}
            disabled={composer.accounts.length < 2}
            onChange={(event) => change({ field: 'account', account: event.target.value })}
          >
            {composer.accounts.map((account) => (
              <option key={account.id} value={account.id}>
                {account.label}
              </option>
            ))}
          </select>
          <Icon name="chevronDown" />
        </label>
        <FromField value={fields.from} choices={composer.from_choices} onChange={(value) => typeIn('from', value)} />
        {field('to', t('To'), to)}
        {showCc && field('cc', t('Cc'))}
        {showBcc && field('bcc', t('Bcc'))}
        {field('subject', t('Subject'))}
      </div>
      <Tools format={composer.format} />
      <textarea
        className="composer-body"
        aria-label={t('Message body')}
        style={{ fontSize: fontPx }}
        value={body}
        onChange={(event) => type(event.target.value)}
        onBlur={flush}
      />
    </section>
  );
}

interface ToggleProps {
  label: string;
  on: boolean;
  showTitle: string;
  hideTitle: string;
  onToggle(on: boolean): void;
}

function Toggle({ label, on, showTitle, hideTitle, onToggle }: ToggleProps) {
  return (
    <button
      type="button"
      className="composer-button composer-toggle"
      aria-pressed={on}
      title={on ? hideTitle : showTitle}
      onClick={() => onToggle(!on)}
    >
      {label}
    </button>
  );
}

/** The From address: typed, or picked from the account's addresses. */
function FromField({ value, choices, onChange }: { value: string; choices: string[]; onChange(value: string): void }) {
  const [isOpen, setOpen] = useState(false);
  const pick = (choice: string) => {
    onChange(choice);
    setOpen(false);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || !isOpen) return;
    event.preventDefault();
    setOpen(false);
  };
  return (
    <div
      className="composer-field composer-from"
      onKeyDown={onKeyDown}
      onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && setOpen(false)}
    >
      <span className="composer-label" aria-hidden>
        {t('From')}
      </span>
      <input aria-label={t('From')} value={value} spellCheck={false} onChange={(event) => onChange(event.target.value)} />
      <button
        type="button"
        className="composer-button"
        aria-label={t('Choose a From address')}
        title={t('Choose a From address')}
        aria-expanded={isOpen}
        onClick={() => setOpen(!isOpen)}
      >
        <Icon name="chevronDown" />
      </button>
      {isOpen && (
        <ul className="composer-choices" role="listbox" aria-label={t('From addresses')}>
          {choices.map((choice) => (
            <li key={choice} role="option" aria-selected={choice === value}>
              <button type="button" onClick={() => pick(choice)}>
                {choice}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Attachments, signature, snippets and the format arrive in later tasks. */
function Tools({ format }: { format: BodyFormat }) {
  const soon = t('Coming soon');
  return (
    <div className="composer-tools" role="toolbar" aria-label={t('Formatting toolbar')}>
      <button type="button" className="composer-button" disabled title={soon} aria-label={t('Attach files')}>
        <Icon name="attachment" />
      </button>
      <button type="button" className="composer-button" disabled title={soon} aria-label={t('Include signature')}>
        <Icon name="signature" />
      </button>
      <button type="button" className="composer-button" disabled title={soon} aria-label={t('Insert snippet')}>
        <Icon name="snippet" />
      </button>
      <button type="button" className="composer-format" disabled title={soon} aria-label={t('Message format')}>
        {format === 'markdown' ? t('Markdown') : t('Plain text')}
        <Icon name="chevronDown" />
      </button>
    </div>
  );
}
