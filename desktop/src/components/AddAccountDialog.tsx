import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';

import type { AccountForm } from '../bindings/AccountForm';
import type { AccountFormChange } from '../bindings/AccountFormChange';
import type { AccountFormField } from '../bindings/AccountFormField';
import type { AddAccountDto } from '../bindings/AddAccountDto';
import type { Intent } from '../bindings/Intent';
import { Icon } from './Icon';

/** How long a toast inside the dialog stays (libadwaita's default). */
const TOAST_MS = 5000;

interface Props {
  dialog: AddAccountDto;
  /** Sends one intent to Rust; the dialog keeps them in order itself. */
  submit(intent: Intent): Promise<void>;
}

/** What is typed. The passwords stay here until Add; Rust only hears
 * whether their fields hold something. */
interface Typed {
  email: string;
  name: string;
  username: string;
  password: string;
  smtpUsername: string;
  smtpPassword: string;
  imapHost: string;
  imapPort: string;
  smtpHost: string;
  smtpPort: string;
}

function serverText(dialog: AddAccountDto) {
  return {
    imapHost: dialog.imap_host,
    imapPort: String(dialog.imap_port),
    smtpHost: dialog.smtp_host,
    smtpPort: String(dialog.smtp_port),
  };
}

/** Sends one intent after the other, so Add cannot overtake what was typed
 * just before it. */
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

/** The typed text. Rust rewrites the server rows now and then (the address's
 * preset, the SMTP port following the security) and says so with a new
 * `revision`; the typed host and port text gives way then. */
function useTyped(dialog: AddAccountDto) {
  const [typed, setTyped] = useState<Typed>(() => ({
    email: '',
    name: '',
    username: '',
    password: '',
    smtpUsername: '',
    smtpPassword: '',
    ...serverText(dialog),
  }));
  const [revision, setRevision] = useState(dialog.revision);
  if (dialog.revision !== revision) {
    setRevision(dialog.revision);
    setTyped((now) => ({ ...now, ...serverText(dialog) }));
  }
  return [typed, setTyped] as const;
}

/** A port as typed; what is not a number is 0, which Rust refuses. */
function portOf(text: string): number {
  const port = Number.parseInt(text, 10);
  return Number.isFinite(port) && port >= 0 ? port : 0;
}

/** The form as typed, for Add. */
function formOf(dialog: AddAccountDto, typed: Typed): AccountForm {
  return {
    email: typed.email,
    name: typed.name,
    provider: dialog.provider,
    username: typed.username,
    password: typed.password,
    split_credentials: dialog.split_credentials,
    smtp_username: typed.smtpUsername,
    smtp_password: typed.smtpPassword,
    imap_host: typed.imapHost,
    imap_port: portOf(typed.imapPort),
    smtp_host: typed.smtpHost,
    smtp_port: portOf(typed.smtpPort),
    smtp_security: dialog.smtp_security,
  };
}

/** Like a GTK dialog, it grows with its rows but does not shrink back when
 * fewer are shown (choosing Microsoft keeps the height Other email had). */
function useKeepsHeight(box: RefObject<HTMLDivElement | null>): number {
  const [tallest, setTallest] = useState(0);
  useLayoutEffect(() => {
    const dialogBox = box.current;
    if (!dialogBox || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(() => setTallest((was) => Math.max(was, dialogBox.offsetHeight)));
    watch.observe(dialogBox);
    return () => watch.disconnect();
  }, [box]);
  return tallest;
}

/** What the rows need: the dialog, the typed text, and how to change both. */
interface Rows {
  dialog: AddAccountDto;
  typed: Typed;
  marked(field: AccountFormField): boolean;
  edit(change: AccountFormChange): void;
  type(field: keyof Typed, value: string): void;
  typeText(field: 'email' | 'imapHost' | 'smtpHost', value: string): void;
  typePort(field: 'imapPort' | 'smtpPort', value: string): void;
  typePassword(field: 'password' | 'smtpPassword', value: string): void;
}

/** GNOME's Add Account dialog. Give it the dialog's id as `key`. */
export function AddAccountDialog({ dialog, submit }: Props) {
  const send = useInOrder(submit);
  const [typed, setTyped] = useTyped(dialog);
  const box = useRef<HTMLDivElement>(null);
  const emailField = useRef<HTMLInputElement>(null);
  const { id, labels } = dialog;
  const edit = (change: AccountFormChange) => send({ type: 'EditAddAccount', id, change });
  const close = () => send({ type: 'CloseAddAccount', id });
  const tallest = useKeepsHeight(box);

  useEffect(() => {
    const before = document.activeElement;
    emailField.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  const type = (field: keyof Typed, value: string) => setTyped((now) => ({ ...now, [field]: value }));
  const rows: Rows = {
    dialog,
    typed,
    marked: (field) => dialog.error_field === field,
    edit,
    type,
    typeText: (field, value) => {
      type(field, value);
      if (field === 'email') edit({ field: 'email', value });
      else edit({ field: field === 'imapHost' ? 'imap_host' : 'smtp_host', value });
    },
    typePort: (field, value) => {
      type(field, value);
      edit({ field: field === 'imapPort' ? 'imap_port' : 'smtp_port', port: portOf(value) });
    },
    typePassword: (field, value) => {
      const was = typed[field] !== '';
      type(field, value);
      const filled = value !== '';
      if (filled === was) return;
      edit(field === 'password' ? { field: 'password_filled', filled } : { field: 'smtp_password_filled', filled });
    },
  };

  const add = () => {
    if (dialog.can_add) send({ type: 'AddAccount', id, form: formOf(dialog, typed) });
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && !event.defaultPrevented) {
      event.preventDefault();
      close();
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(box.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog add-account-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="add-account-title"
        ref={box}
        style={tallest ? { minHeight: tallest } : undefined}
        onKeyDown={onKeyDown}
      >
        <header className="add-account-header">
          <button type="button" className="pill" onClick={close}>
            {labels.cancel}
          </button>
          <h2 id="add-account-title">{labels.title}</h2>
          {dialog.waiting_for_browser && <span className="spinner" role="progressbar" aria-label={labels.waiting} />}
          <button type="button" className="pill suggested" disabled={!dialog.can_add} onClick={add}>
            {labels.add}
          </button>
          <button type="button" className="round-close" aria-label={labels.close} title={labels.close} onClick={close}>
            <Icon name="close" />
          </button>
        </header>
        <div className="add-account-page">
          <AccountRows {...rows} emailField={emailField} />
          {dialog.is_browser_sign_in ? <BrowserSignInRow dialog={dialog} /> : <ServerSettings {...rows} />}
        </div>
        <DialogToast toast={dialog.toast} />
      </div>
    </div>
  );
}

/** Address, name, provider and, for a password account, how to sign in. */
function AccountRows({
  dialog,
  typed,
  marked,
  edit,
  type,
  typeText,
  typePassword,
  emailField,
}: Rows & { emailField: RefObject<HTMLInputElement | null> }) {
  const { labels } = dialog;
  const isPassword = !dialog.is_browser_sign_in;
  return (
    <div className="boxed-list">
      <EntryRow
        title={labels.email}
        value={typed.email}
        error={marked('email')}
        inputRef={emailField}
        onChange={(value) => typeText('email', value)}
      />
      <EntryRow title={labels.name} value={typed.name} onChange={(value) => type('name', value)} />
      <ChoiceRow
        title={labels.provider}
        error={marked('provider')}
        value={dialog.provider}
        options={dialog.providers.map((option) => ({ value: option.provider, label: option.label }))}
        onChoose={(provider) => edit({ field: 'provider', provider })}
      />
      {isPassword && (
        <>
          <EntryRow title={labels.username} value={typed.username} onChange={(value) => type('username', value)} />
          <PasswordRow
            title={labels.password}
            peekLabel={labels.show_password}
            value={typed.password}
            error={marked('password')}
            onChange={(value) => typePassword('password', value)}
          />
          <SwitchRow
            title={labels.split}
            detail={labels.split_detail}
            on={dialog.split_credentials}
            onToggle={(on) => edit({ field: 'split_credentials', on })}
          />
        </>
      )}
      {isPassword && dialog.split_credentials && (
        <>
          <EntryRow title={labels.smtp_username} value={typed.smtpUsername} onChange={(value) => type('smtpUsername', value)} />
          <PasswordRow
            title={labels.smtp_password}
            peekLabel={labels.show_password}
            value={typed.smtpPassword}
            error={marked('smtp_password')}
            onChange={(value) => typePassword('smtpPassword', value)}
          />
        </>
      )}
    </div>
  );
}

/** The "Server Settings" expander and its rows. */
function ServerSettings({ dialog, typed, marked, edit, typeText, typePort }: Rows) {
  const { labels } = dialog;
  return (
    <div className="boxed-list">
      <button
        type="button"
        className="expander-row"
        aria-expanded={dialog.servers_expanded}
        onClick={() => edit({ field: 'servers_expanded', on: !dialog.servers_expanded })}
      >
        <span className="row-text">
          <span className="row-title">{labels.servers}</span>
          <span className="row-detail">{labels.servers_detail}</span>
        </span>
        <Icon name={dialog.servers_expanded ? 'chevronUp' : 'chevronDown'} />
      </button>
      {dialog.servers_expanded && (
        <>
          <EntryRow
            title={labels.imap_host}
            value={typed.imapHost}
            error={marked('imap_host')}
            onChange={(value) => typeText('imapHost', value)}
          />
          <SpinRow
            title={labels.imap_port}
            value={typed.imapPort}
            error={marked('imap_port')}
            onChange={(value) => typePort('imapPort', value)}
          />
          <EntryRow
            title={labels.smtp_host}
            value={typed.smtpHost}
            error={marked('smtp_host')}
            onChange={(value) => typeText('smtpHost', value)}
          />
          <SpinRow
            title={labels.smtp_port}
            value={typed.smtpPort}
            error={marked('smtp_port')}
            onChange={(value) => typePort('smtpPort', value)}
          />
          <ChoiceRow
            title={labels.smtp_security}
            value={dialog.smtp_security}
            options={dialog.securities.map((option) => ({ value: option.security, label: option.label }))}
            onChoose={(security) => edit({ field: 'smtp_security', security })}
          />
        </>
      )}
    </div>
  );
}

function BrowserSignInRow({ dialog }: { dialog: AddAccountDto }) {
  return (
    <div className="boxed-list">
      <div className="plain-row">
        <span className="row-text">
          <span className="row-title">{dialog.labels.browser}</span>
          <span className="row-detail">{dialog.labels.browser_detail}</span>
        </span>
      </div>
    </div>
  );
}

function EntryRow({
  title,
  value,
  error = false,
  inputRef,
  inputType = 'text',
  trailing,
  onChange,
}: {
  title: string;
  value: string;
  error?: boolean;
  inputRef?: RefObject<HTMLInputElement | null>;
  inputType?: 'text' | 'password';
  trailing?: ReactNode;
  onChange(value: string): void;
}) {
  return (
    <div className={'entry-row' + (value === '' ? '' : ' filled') + (error ? ' error' : '')}>
      <label>
        <span className="entry-title">{title}</span>
        <input
          ref={inputRef}
          type={inputType}
          value={value}
          spellCheck={false}
          autoComplete="off"
          aria-invalid={error || undefined}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      {trailing}
    </div>
  );
}

function PasswordRow(props: { title: string; peekLabel: string; value: string; error: boolean; onChange(value: string): void }) {
  const [peek, setPeek] = useState(false);
  const peekButton = (
    <button
      type="button"
      className="row-button"
      aria-label={props.peekLabel}
      title={props.peekLabel}
      aria-pressed={peek}
      onClick={() => setPeek((shown) => !shown)}
    >
      <Icon name="peek" />
    </button>
  );
  return <EntryRow {...props} inputType={peek ? 'text' : 'password'} trailing={peekButton} />;
}

function SpinRow({
  title,
  value,
  error,
  onChange,
}: {
  title: string;
  value: string;
  error: boolean;
  onChange(value: string): void;
}) {
  const step = (by: number) => onChange(String(Math.min(65535, Math.max(1, portOf(value) + by))));
  return (
    <div className={'spin-row' + (error ? ' error' : '')}>
      <label>
        <span className="row-title">{title}</span>
        <input
          type="text"
          inputMode="numeric"
          value={value}
          aria-invalid={error || undefined}
          onChange={(event) => onChange(event.target.value.replace(/[^0-9]/g, ''))}
        />
      </label>
      <button type="button" className="row-button" aria-label="−" onClick={() => step(-1)}>
        <Icon name="minus" />
      </button>
      <button type="button" className="row-button" aria-label="+" onClick={() => step(1)}>
        <Icon name="add" />
      </button>
    </div>
  );
}

function SwitchRow({ title, detail, on, onToggle }: { title: string; detail: string; on: boolean; onToggle(on: boolean): void }) {
  return (
    <div className="plain-row">
      <span className="row-text">
        <span className="row-title">{title}</span>
        <span className="row-detail">{detail}</span>
      </span>
      <button type="button" className="switch" role="switch" aria-checked={on} aria-label={title} onClick={() => onToggle(!on)}>
        <span className="switch-knob" />
      </button>
    </div>
  );
}

/** A row whose value is picked from a short list in a popover, as GNOME's
 * combo rows do. */
function ChoiceRow<T extends string>({
  title,
  value,
  options,
  error = false,
  onChoose,
}: {
  title: string;
  value: T;
  options: { value: T; label: string }[];
  error?: boolean;
  onChoose(value: T): void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [place, setPlace] = useState<CSSProperties>({ visibility: 'hidden' });
  const shown = options.find((option) => option.value === value)?.label ?? '';
  const shut = () => {
    setOpen(false);
    button.current?.focus();
  };
  const choose = (chosen: T) => {
    shut();
    if (chosen !== value) onChoose(chosen);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      shut();
    }
  };
  // In the list, arrows and Tab move between the choices; Tab does not leave
  // it (the dialog would take focus back to its first button).
  const onListKey = (event: KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1, Tab: event.shiftKey ? -1 : 1 }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    const choices = Array.from(list.current?.querySelectorAll('button') ?? []);
    const at = choices.indexOf(document.activeElement as HTMLButtonElement);
    choices[(at + step + choices.length) % choices.length]?.focus();
  };
  // Like a GTK popover, the list leaves the dialog: it lies on the window,
  // over its toasts, under the row or above it when the window ends. Keys
  // in it still reach this row (React passes them through the portal).
  useLayoutEffect(() => {
    if (!open) return;
    const placeList = () => {
      if (!button.current || !list.current) return;
      const row = button.current.getBoundingClientRect();
      const height = list.current.offsetHeight;
      const right = window.innerWidth - row.right + 8;
      const below = row.bottom - 4;
      setPlace(below + height <= window.innerHeight ? { top: below, right } : { top: Math.max(4, row.top + 4 - height), right });
    };
    placeList();
    list.current?.querySelector<HTMLElement>('[aria-selected="true"] button')?.focus({ preventScroll: true });
    window.addEventListener('resize', placeList);
    return () => window.removeEventListener('resize', placeList);
  }, [open]);
  return (
    <div className={'choice-row' + (error ? ' error' : '')} onKeyDown={onKeyDown}>
      <button
        type="button"
        className="choice-button"
        ref={button}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => {
          setPlace({ visibility: 'hidden' });
          setOpen(!open);
        }}
      >
        <span className="row-title">{title}</span>
        <span className="choice-value">{shown}</span>
        <Icon name="chevronDown" />
      </button>
      {open &&
        createPortal(
          <>
            <div className="choice-dismiss" onMouseDown={shut} />
            <ul className="choice-popover" role="listbox" aria-label={title} ref={list} style={place} onKeyDown={onListKey}>
              {options.map((option) => (
                <li key={option.value} role="option" aria-selected={option.value === value}>
                  <button type="button" onClick={() => choose(option.value)}>
                    <span>{option.label}</span>
                    {option.value === value && <Icon name="check" />}
                  </button>
                </li>
              ))}
            </ul>
          </>,
          document.body,
        )}
    </div>
  );
}

/** The dialog's own toast: each new `number` shows for a few seconds. */
function DialogToast({ toast }: { toast: AddAccountDto['toast'] }) {
  const [hidden, setHidden] = useState<number | null>(null);
  const number = toast?.number ?? null;
  useEffect(() => {
    if (number === null) return;
    const timer = window.setTimeout(() => setHidden(number), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [number]);
  if (!toast || hidden === toast.number) return null;
  return (
    <div className="dialog-toast" role="status" key={toast.number}>
      {toast.text}
    </div>
  );
}
