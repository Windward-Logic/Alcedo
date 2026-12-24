// The message being written, in the reader's place or in a window of its own.
// Rust owns what it is (its account, its format, whether it may be discarded);
// this screen holds what is being typed and tells Rust: a header field on each
// change, the body when typing pauses.
import {
  type KeyboardEvent,
  type MutableRefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';

import type { ComposerChange } from '../bindings/ComposerChange';
import type { ComposerDto } from '../bindings/ComposerDto';
import type { Intent } from '../bindings/Intent';
import type { RecipientField as RecipientFieldName } from '../bindings/RecipientField';
import { ExtensionComposerTools, isFromComposerTools } from '../extension/ExtensionComposerTools';
import { extensionRegistry } from '../extension/registry';
import { t } from '../i18n/t';
import { matches } from '../state/shortcuts';
import { ComposeOptionsMenu } from './ComposeOptionsMenu';
import { ComposerBody } from './ComposerBody';
import { ComposerPgpRow } from './ComposerPgpRow';
import { ComposerSendMenu } from './ComposerSendMenu';
import { HelpButton } from './HelpButton';
import { Icon } from './Icon';
import { RecipientField, type RecipientActions } from './RecipientField';
import { TitleBar } from './TitleBar';
import { useFileDrop } from '../state/useFileDrop';
import './Composer.css';

/** The pause after which the body goes to Rust, as GNOME saves its drafts. */
export const BODY_PAUSE_MS = 200;

interface Props {
  composer: ComposerDto;
  /** In the main window it may move to a window of its own; in its own
   * window, the window's close button does what Discard does. */
  place: 'inline' | 'window';
  /** The body's text size in pixels. */
  fontPx: number;
  /** Whether misspelled words are underlined (GNOME's `spell-check-inline`). */
  spellCheck?: boolean;
  submit(intent: Intent): Promise<void>;
  /** Filled in with a way to send an intent after the body as typed, in
   * order. The main window sends a folder click through it: another
   * account's folder rewrites the body, so what was just typed must reach
   * Rust first. */
  sendAfterBodyRef?: MutableRefObject<((intent: Intent) => void) | null>;
}

/** The compact breakpoint: below
 * it the inline composer's header folds its extras into "Compose Options". */
const COMPACT_QUERY = '(max-width: 1040px)';

function useCompactHeader(isInline: boolean): boolean {
  const media = () => (isInline && typeof window.matchMedia === 'function' ? window.matchMedia(COMPACT_QUERY) : null);
  const subscribe = (notify: () => void) => {
    const list = media();
    list?.addEventListener('change', notify);
    return () => list?.removeEventListener('change', notify);
  };
  return useSyncExternalStore(subscribe, () => media()?.matches ?? false);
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

/** The header fields as typed; for To, Cc and Bcc that is what stands after
 * the chips. Rust rewrites From now and then (another account), and says so
 * with a new `revision`; it rewrites the typed recipients when a chip is taken
 * back for editing, and says so with a new `pending_revision`. */
function useFields(composer: ComposerDto) {
  const [fields, setFields] = useState({
    to: composer.to.pending,
    cc: composer.cc.pending,
    bcc: composer.bcc.pending,
    subject: composer.subject,
    from: composer.from,
  });
  const [revision, setRevision] = useState(composer.revision);
  if (composer.revision !== revision) {
    setRevision(composer.revision);
    setFields((typed) => ({ ...typed, from: composer.from }));
  }
  const [pendingRevision, setPendingRevision] = useState(composer.pending_revision);
  if (composer.pending_revision !== pendingRevision) {
    setPendingRevision(composer.pending_revision);
    setFields((typed) => ({ ...typed, to: composer.to.pending, cc: composer.cc.pending, bcc: composer.bcc.pending }));
  }
  const setField = (field: TextField, value: string) => setFields((typed) => ({ ...typed, [field]: value }));
  return [fields, setField] as const;
}

/** The body as typed, sent after a pause and whenever `flush` is called.
 * Rust rewrites it now and then (another format, the HTML source made safe)
 * and says so with a new `body_revision`; the typed body gives way then. */
function useBody(composer: ComposerDto, send: (intent: Intent) => void) {
  const [body, setBody] = useState(composer.body);
  const [revision, setRevision] = useState(composer.body_revision);
  if (composer.body_revision !== revision) {
    setRevision(composer.body_revision);
    setBody(composer.body);
  }
  const unsent = useRef<{ body: string; format: ComposerDto['format'] } | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const flush = useCallback(() => {
    window.clearTimeout(timer.current);
    if (!unsent.current) return;
    send({ type: 'ComposerBody', id: composer.id, ...unsent.current });
    unsent.current = null;
  }, [composer.id, send]);
  const takeBody = () => {
    window.clearTimeout(timer.current);
    unsent.current = null;
    return body;
  };
  const type = (text: string) => {
    setBody(text);
    unsent.current = { body: text, format: composer.format };
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(flush, BODY_PAUSE_MS);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  // Rust rewrote the body (another account's signature, another format): what
  // was typed before then must not go back to Rust over the new one.
  useEffect(() => {
    window.clearTimeout(timer.current);
    unsent.current = null;
  }, [composer.body_revision]);
  return { body, type, flush, takeBody };
}

// eslint-disable-next-line max-lines-per-function
export function Composer({ composer, place, fontPx, spellCheck = true, submit, sendAfterBodyRef }: Props) {
  const send = useInOrder(submit);
  const [fields, setField] = useFields(composer);
  const { body, type, flush, takeBody } = useBody(composer, send);
  useEffect(() => {
    if (!sendAfterBodyRef) return;
    sendAfterBodyRef.current = (intent) => {
      flush();
      send(intent);
    };
    return () => {
      sendAfterBodyRef.current = null;
    };
  }, [sendAfterBodyRef, flush, send]);
  const [showCc, setShowCc] = useState(composer.cc.chips.length > 0 || composer.cc.pending !== '');
  const [showBcc, setShowBcc] = useState(composer.bcc.chips.length > 0 || composer.bcc.pending !== '');
  const isCompact = useCompactHeader(place === 'inline');
  const to = useRef<HTMLInputElement>(null);
  const cc = useRef<HTMLInputElement>(null);
  const bcc = useRef<HTMLInputElement>(null);
  const { id, is_shown: isShown } = composer;
  const section = useRef<HTMLElement>(null);
  // Files dropped on the message: Rust reads them, pictures dropped on the
  // body go inline.
  const isDropping = useFileDrop(section, isShown, (paths, overBody) =>
    send({ type: 'AttachPaths', id, paths, over_body: overBody }),
  );

  const change = (edit: ComposerChange) => send({ type: 'ComposerEdit', id, change: edit });
  const typeIn = (field: TextField, value: string) => {
    setField(field, value);
    change({ field, value });
  };
  const recipients = (field: RecipientFieldName): RecipientActions => ({
    commit: () => send({ type: 'RecipientCommit', id, field }),
    add: (text) => send({ type: 'RecipientAdd', id, field, text }),
    addGroup: (group) => send({ type: 'RecipientAddGroup', id, field, group }),
    remove: (text) => send({ type: 'RecipientRemove', id, field, text }),
    edit: (text) => send({ type: 'RecipientEdit', id, field, text }),
  });
  const recipientProps = (name: RecipientFieldName, label: string) => ({
    label,
    id: name,
    chips: composer[name].chips,
    text: fields[name],
    onType: (value: string) => typeIn(name, value),
    onClear: () => setField(name, ''),
    actions: recipients(name),
  });
  const discard = () => {
    flush();
    send({ type: 'Discard', id });
  };
  // The body as typed goes first, so Rust checks and sends what is on screen.
  const sendMessage = () => {
    flush();
    send({ type: 'Send', id });
  };
  // The same for an extension's other way to send.
  const sendAnotherWay = (action: string) => {
    flush();
    send({ type: 'RunSendAction', id, action });
  };
  // An extension's composer tool reads the body Rust holds, so the HTML
  // source view is left first (as a format switch leaves it) and what is
  // typed goes before it, in order.
  const leaveSource = useRef<(() => void) | null>(null);
  const runTool = useCallback(
    (tool: string, payload: unknown = null) => {
      leaveSource.current?.();
      flush();
      send({ type: 'RunComposerTool', id: composer.id, tool, payload });
    },
    [composer.id, flush, send],
  );
  // The extension's own dialog runs later steps through the same path.
  useEffect(() => extensionRegistry.registerComposer(composer.id, runTool), [composer.id, runTool]);
  const runToolWithLetter = (letter: string) => {
    const tool = composer.tools.find((candidate) => candidate.shortcut?.key === letter);
    if (tool) runTool(tool.tool);
  };
  // The body as typed goes first here too: the window shows what Rust has.
  const popOut = () => {
    flush();
    send({ type: 'PopOut', id });
  };

  // The window's close button: Rust asks, and the page discards as its own
  // button does, so what was just typed is kept or asked about first.
  const closeRequest = useRef(composer.close_request);
  useEffect(() => {
    if (composer.close_request === closeRequest.current) return;
    closeRequest.current = composer.close_request;
    discard();
    // Only a new request closes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [composer.close_request]);

  // Compose and Forward put the keyboard in To, each time it is asked for; a
  // reply puts it in the body, which the body area takes care of.
  useEffect(() => {
    if (composer.focus === 'to') to.current?.focus();
    // Only a new request for the keyboard asks.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [composer.focus_request]);
  // Hidden behind a mail, the text must be with Rust.
  useEffect(() => {
    if (!isShown) flush();
  }, [isShown, flush]);

  // Escape discards while the keyboard is in the composer, and Ctrl+Enter
  // sends (GNOME's keys); the From list and a dialog keep their own, and so
  // do the extensions' tools. A tool's keys run it here, before a window
  // shortcut on the same keys (which only sees what is left).
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.defaultPrevented || isFromComposerTools(event)) return;
    const tool = composer.tools.find((candidate) => candidate.shortcut && matches(candidate.shortcut, event.nativeEvent));
    if (tool) {
      event.preventDefault();
      runTool(tool.tool);
      return;
    }
    if (event.key === 'Enter' && event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey) {
      event.preventDefault();
      sendMessage();
      return;
    }
    if (event.key !== 'Escape') return;
    event.preventDefault();
    discard();
  };

  const subject = (
    <label className="composer-field">
      <span className="composer-label">{t('Subject')}</span>
      <input value={fields.subject} spellCheck onChange={(event) => typeIn('subject', event.target.value)} />
    </label>
  );

  // In a window of its own the composer's top row is the window's title bar.
  const Header = place === 'window' ? TitleBar : 'header';
  // Focusable, so a click between the fields keeps Escape working.
  return (
    <section
      ref={section}
      tabIndex={-1}
      className={isDropping ? 'composer is-dropping' : 'composer'}
      aria-label={t('Compose')} hidden={!isShown} onKeyDown={onKeyDown}>
      <Header className="composer-header">
        <button
          type="button"
          className="composer-button"
          aria-label={t('Discard Draft')}
          title={t('Discard Draft (Esc)')}
          onClick={discard}
        >
          <Icon name="trash" />
        </button>
        {isCompact ? (
          <span className="composer-heading" />
        ) : (
          <div className="composer-heading">
            <h2 className="composer-title">{t('Compose')}</h2>
            {composer.status && (
              <p className="composer-status" role="status">
                {composer.status}
              </p>
            )}
          </div>
        )}
        {isCompact ? (
          <ComposeOptionsMenu
            showCc={showCc}
            showBcc={showBcc}
            onToggleCc={setShowCc}
            onToggleBcc={setShowBcc}
            onPopOut={place === 'inline' ? popOut : undefined}
            send={send}
          />
        ) : (
          <>
            {/* GNOME's composer "?" (composer.rs). */}
            <HelpButton topic="compose" label={t('Help')} className="composer-help" send={send} />
            <Toggle label={t('Cc')} on={showCc} showTitle={t('Show Cc')} hideTitle={t('Hide Cc')} onToggle={setShowCc} />
            <Toggle label={t('Bcc')} on={showBcc} showTitle={t('Show Bcc')} hideTitle={t('Hide Bcc')} onToggle={setShowBcc} />
            {place === 'inline' && (
              <button
                type="button"
                className="composer-button"
                title={t('Open in New Window')}
                aria-label={t('Open in New Window')}
                onClick={popOut}
              >
                <Icon name="newWindow" />
              </button>
            )}
          </>
        )}
        <button
          type="button"
          className="composer-send"
          title={t('Send (Ctrl+Enter)')}
          aria-label={isCompact ? t('Send') : undefined}
          onClick={sendMessage}
        >
          <Icon name="send" />
          {!isCompact && t('Send')}
        </button>
        {composer.send_menu.length > 0 && <ComposerSendMenu items={composer.send_menu} onChoose={sendAnotherWay} />}
      </Header>
      {composer.disclosure && (
        <p className="composer-disclosure" role="status">
          {composer.disclosure}
        </p>
      )}
      {composer.pgp && <ComposerPgpRow pgp={composer.pgp} change={change} />}
      <div className="composer-fields">
        <label className="composer-field composer-account">
          <span className="composer-label">{t('Account')}</span>
          <select
            value={composer.account}
            disabled={composer.accounts.length < 2}
            onChange={(event) => {
              // Another account may convert the body; Rust needs it first.
              flush();
              change({ field: 'account', account: event.target.value });
            }}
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
        <RecipientField {...recipientProps('to', t('To'))} inputRef={to} />
        {showCc && <RecipientField {...recipientProps('cc', t('Cc'))} inputRef={cc} />}
        {showBcc && <RecipientField {...recipientProps('bcc', t('Bcc'))} inputRef={bcc} />}
        {subject}
      </div>
      <ComposerBody
        composer={composer}
        fontPx={fontPx}
        spellCheck={spellCheck}
        channel={{
          body,
          type,
          flush,
          takeBody,
          send,
          manageSnippets: () => void send({ type: 'ManageSnippets' }),
          onEscape: discard,
          onSend: sendMessage,
          runTool,
          onToolKey: runToolWithLetter,
          leaveSourceRef: leaveSource,
        }}
      />
      <ExtensionComposerTools composerId={id} />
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
