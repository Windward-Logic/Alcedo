import { type KeyboardEvent, type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react';

import type { AccountForm } from '../bindings/AccountForm';
import type { AccountFormChange } from '../bindings/AccountFormChange';
import type { AccountFormField } from '../bindings/AccountFormField';
import type { AddAccountDto } from '../bindings/AddAccountDto';
import type { Intent } from '../bindings/Intent';
import { Icon } from './Icon';
import { ChoiceRow, DialogToast, EntryRow, PasswordRow, SpinRow, SwitchRow, portOf, useInOrder } from './rows';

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
// eslint-disable-next-line max-lines-per-function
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
// eslint-disable-next-line max-lines-per-function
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
