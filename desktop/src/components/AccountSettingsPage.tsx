import { useEffect, useRef, useState } from 'react';

import type { AccountPasswords } from '../bindings/AccountPasswords';
import type { AccountSettingsChange } from '../bindings/AccountSettingsChange';
import type { AccountSettingsDto } from '../bindings/AccountSettingsDto';
import type { ConfirmDto } from '../bindings/ConfirmDto';
import type { Intent } from '../bindings/Intent';
import { AccountChip } from './AccountChip';
import { AccountPgpSection } from './AccountPgpSection';
import { ColorButton } from './ColorButton';
import { ConfirmDialog } from './ConfirmDialog';
import { Icon } from './Icon';
import { IdentityDialog } from './IdentityDialog';
import { GroupHelp } from './PreferencesTabs';
import { SignatureDialog } from './SignatureDialog';
import { ChoiceRow, EntryRow, PasswordRow, SpinRow, SwitchRow, portOf } from './rows';

interface Props {
  page: AccountSettingsDto;
  /** "Save changes to …?", while it is asked. */
  question: ConfirmDto | null;
  /** "Remove account?", while it is asked. */
  removeQuestion: ConfirmDto | null;
  /** Sends in order (the window's queue). */
  send(intent: Intent): void;
  /** Sends after the body being written in the main window, so a removal
   * that moves the message cannot overtake its last words. */
  sendAfterBody(intent: Intent): void;
  /** The editor's text size and spell checking, for the signature. */
  fontPx: number;
  spellCheck: boolean;
  /** "Help", for the group "?" buttons. */
  helpLabel: string;
}

/** What is typed. The passwords stay here until Save; Rust only hears
 * whether their fields still hold the saved-password placeholder. */
interface Typed {
  displayName: string;
  email: string;
  senderName: string;
  chip: string;
  username: string;
  smtpUsername: string;
  imapHost: string;
  imapPort: string;
  smtpHost: string;
  smtpPort: string;
  catchAll: string;
  password: string;
  smtpPassword: string;
}

function rowsOf(page: AccountSettingsDto) {
  return {
    displayName: page.display_name,
    email: page.email,
    senderName: page.sender_name,
    chip: page.chip,
    username: page.username,
    smtpUsername: page.smtp_username,
    imapHost: page.imap_host,
    imapPort: String(page.imap_port),
    smtpHost: page.smtp_host,
    smtpPort: String(page.smtp_port),
    catchAll: page.catch_all,
  };
}

/** The typed text. A new `revision` means Rust rewrote rows (the chip cut
 * down, the SMTP port following its security): the typed text gives way. A
 * new `resets` means the page is the saved account again: the passwords go
 * back to the placeholder too. */
function useTyped(page: AccountSettingsDto) {
  const mask = page.labels.password_mask;
  const [typed, setTyped] = useState<Typed>(() => ({ ...rowsOf(page), password: mask, smtpPassword: mask }));
  const [seen, setSeen] = useState({ revision: page.revision, resets: page.resets });
  if (page.revision !== seen.revision || page.resets !== seen.resets) {
    const reset = page.resets !== seen.resets;
    setSeen({ revision: page.revision, resets: page.resets });
    setTyped((now) => ({ ...now, ...rowsOf(page), ...(reset ? { password: mask, smtpPassword: mask } : {}) }));
  }
  return [typed, setTyped] as const;
}

/** A password field, only when it was changed from the placeholder. */
function passwordsOf(page: AccountSettingsDto, typed: Typed): AccountPasswords {
  return {
    password: page.password_changed ? typed.password : null,
    smtp_password: page.smtp_password_changed ? typed.smtpPassword : null,
  };
}

/** GNOME's account page: the hero, Identity (with the signature), From
 * addresses, Incoming and Outgoing mail, Authentication, Save and Remove
 * Account. Give it the page's id as `key`. */
// eslint-disable-next-line max-lines-per-function
export function AccountSettingsPage({ page, question, removeQuestion, send, sendAfterBody, fontPx, spellCheck, helpLabel }: Props) {
  const [typed, setTyped] = useTyped(page);
  const { id, labels } = page;
  const passwordInput = useRef<HTMLInputElement>(null);
  // The sign-in banner's button: the password takes the keyboard, its text
  // selected so typing replaces it, and the page scrolls to it (GNOME's
  // grab_focus on the row).
  useEffect(() => {
    const element = passwordInput.current;
    if (page.sign_in_focus === 0 || !element) return;
    element.focus();
    element.select();
    element.scrollIntoView?.({ block: 'center' });
  }, [page.sign_in_focus]);
  const edit = (change: AccountSettingsChange) => send({ type: 'EditAccountSettings', page: id, change });
  const marked = (field: AccountSettingsDto['error_field']) => page.error_field === field;
  const type = (field: keyof Typed, value: string) => setTyped((now) => ({ ...now, [field]: value }));
  const text = (field: keyof Typed, change: (value: string) => AccountSettingsChange) => (value: string) => {
    type(field, value);
    edit(change(value));
  };
  const port = (field: 'imapPort' | 'smtpPort') => (value: string) => {
    type(field, value);
    const typedPort = portOf(value);
    edit(field === 'imapPort' ? { field: 'imap_port', port: typedPort } : { field: 'smtp_port', port: typedPort });
  };
  // GNOME's `subpage_is_dirty`: neither the placeholder nor an emptied field is a new password.
  const isNewPassword = (value: string) => value !== '' && value !== labels.password_mask;
  const password = (field: 'password' | 'smtpPassword') => (value: string) => {
    const was = isNewPassword(typed[field]);
    type(field, value);
    const changed = isNewPassword(value);
    if (changed === was) return;
    edit(field === 'password' ? { field: 'password_changed', changed } : { field: 'smtp_password_changed', changed });
  };
  const save = () => {
    if (page.can_save) send({ type: 'SaveAccountSettings', page: id, passwords: passwordsOf(page, typed) });
  };
  const answer = (accept: boolean, _date: string | null, other = false) => {
    const choice = accept ? 'save' : other ? 'discard' : 'cancel';
    send({ type: 'AnswerLeaveAccountPage', page: id, answer: choice, passwords: passwordsOf(page, typed) });
  };
  const answerRemove = (accept: boolean) => {
    if (accept) sendAfterBody({ type: 'AnswerRemoveAccount', page: id, answer: 'remove' });
    else send({ type: 'AnswerRemoveAccount', page: id, answer: 'cancel' });
  };

  return (
    <div className="prefs-page">
      <div className="account-hero">
        <AccountChip chip={page.hero_chip} size={72} />
        <span className="account-hero-name">{page.hero_name}</span>
        <span className="account-hero-email">{page.hero_email}</span>
      </div>

      <section className="prefs-group">
        <h3 className="prefs-group-title">{labels.identity}</h3>
        <p className="prefs-group-detail">{labels.identity_detail}</p>
        <div className="boxed-list">
          <EntryRow
            title={labels.display_name}
            value={typed.displayName}
            onChange={text('displayName', (value) => ({ field: 'display_name', value }))}
          />
          <EntryRow
            title={labels.email}
            value={typed.email}
            error={marked('email')}
            onChange={text('email', (value) => ({ field: 'email', value }))}
          />
          <EntryRow
            title={labels.sender_name}
            value={typed.senderName}
            onChange={text('senderName', (value) => ({ field: 'sender_name', value }))}
          />
          <EntryRow title={labels.chip} value={typed.chip} onChange={text('chip', (value) => ({ field: 'chip', value }))} />
          <div className="plain-row">
            <span className="row-text">
              <span className="row-title">{labels.background}</span>
              <span className="row-detail">{labels.background_detail}</span>
            </span>
            <ColorButton
              color={page.accent}
              title={labels.chip_color}
              customLabel={labels.custom_color}
              onChoose={(color) => edit({ field: 'accent', color })}
            />
          </div>
          <PhotoRow page={page} send={send} onClear={() => edit({ field: 'clear_photo' })} />
          <div className="plain-row">
            <span className="row-text">
              <span className="row-title">{labels.sign_in_method}</span>
              <span className="row-detail">{page.sign_in_method}</span>
            </span>
          </div>
          <SignatureRow page={page} send={send} />
        </div>
      </section>

      <FromAddresses
        page={page}
        catchAll={typed.catchAll}
        onCatchAll={(value) => {
          type('catchAll', value);
          send({ type: 'EditFromAddresses', page: id, change: { field: 'catch_all_domains', value } });
        }}
        helpLabel={helpLabel}
        send={send}
      />

      <section className="prefs-group">
        <h3 className="prefs-group-title">{labels.incoming}</h3>
        <div className="boxed-list">
          <EntryRow
            title={labels.imap_host}
            value={typed.imapHost}
            error={marked('imap_host')}
            disabled={!page.hosts_editable}
            onChange={text('imapHost', (value) => ({ field: 'imap_host', value }))}
          />
          <SpinRow title={labels.imap_port} value={typed.imapPort} error={marked('imap_port')} onChange={port('imapPort')} />
        </div>
      </section>

      <section className="prefs-group">
        <h3 className="prefs-group-title">{labels.outgoing}</h3>
        <div className="boxed-list">
          <EntryRow
            title={labels.smtp_host}
            value={typed.smtpHost}
            error={marked('smtp_host')}
            disabled={!page.hosts_editable}
            onChange={text('smtpHost', (value) => ({ field: 'smtp_host', value }))}
          />
          <SpinRow title={labels.smtp_port} value={typed.smtpPort} error={marked('smtp_port')} onChange={port('smtpPort')} />
          <ChoiceRow
            title={labels.smtp_security}
            detail={labels.smtp_security_detail}
            value={page.smtp_security}
            options={labels.securities.map((option) => ({ value: option.security, label: option.label }))}
            onChoose={(security) => edit({ field: 'smtp_security', security })}
          />
        </div>
      </section>

      <section className="prefs-group">
        <h3 className="prefs-group-title">{labels.authentication}</h3>
        {labels.authentication_detail && <p className="prefs-group-detail">{labels.authentication_detail}</p>}
        <div className="boxed-list">
          {page.is_browser_sign_in ? (
            <button
              type="button"
              className="action-row"
              disabled={page.signing_in}
              onClick={() => send({ type: 'SignInAgain', account: page.account })}
            >
              <span className="row-text">
                <span className="row-title">{labels.sign_in_again}</span>
                <span className="row-detail">{labels.sign_in_again_detail}</span>
              </span>
              {page.signing_in && <span className="spinner" role="progressbar" aria-label={labels.sign_in_again} />}
            </button>
          ) : (
            <>
              <SwitchRow
                title={labels.split}
                detail={labels.split_detail}
                on={page.split_credentials}
                onToggle={(on) => edit({ field: 'split_credentials', on })}
              />
              <EntryRow
                title={labels.username}
                value={typed.username}
                onChange={text('username', (value) => ({ field: 'username', value }))}
              />
              <PasswordRow
                title={labels.password}
                peekLabel={labels.show_password}
                value={typed.password}
                error={false}
                inputRef={passwordInput}
                onChange={password('password')}
              />
              {page.split_credentials && (
                <>
                  <EntryRow
                    title={labels.smtp_username}
                    value={typed.smtpUsername}
                    onChange={text('smtpUsername', (value) => ({ field: 'smtp_username', value }))}
                  />
                  <PasswordRow
                    title={labels.smtp_password}
                    peekLabel={labels.show_password}
                    value={typed.smtpPassword}
                    error={false}
                    onChange={password('smtpPassword')}
                  />
                </>
              )}
            </>
          )}
        </div>
      </section>

      {page.pgp && (
        <AccountPgpSection page={id} pgp={page.pgp} peekLabel={labels.show_password} helpLabel={helpLabel} send={send} />
      )}

      <section className="prefs-group">
        <button type="button" className="button-row suggested" disabled={!page.can_save} onClick={save}>
          {labels.save}
        </button>
      </section>

      {/* GNOME's destructive button row, alone in the page's last group. */}
      <section className="prefs-group">
        <button
          type="button"
          className="button-row destructive remove-account"
          onClick={() => send({ type: 'AskRemoveAccount', page: id })}
        >
          {labels.remove_account}
        </button>
      </section>

      {question && <ConfirmDialog key={question.id} confirm={question} onAnswer={answer} />}
      {removeQuestion && (
        <ConfirmDialog key={`remove-${removeQuestion.id}`} confirm={removeQuestion} onAnswer={answerRemove} />
      )}
      {page.identity_dialog && (
        <IdentityDialog key={page.identity_dialog.id} page={id} dialog={page.identity_dialog} send={send} />
      )}
      {page.signature_dialog && (
        <SignatureDialog
          key={page.signature_dialog.id}
          dialog={page.signature_dialog}
          fontPx={fontPx}
          spellCheck={spellCheck}
          send={send}
        />
      )}
    </div>
  );
}

/** "Signature": its first line; the row and its pencil open the dialog. */
function SignatureRow({ page, send }: { page: AccountSettingsDto; send(intent: Intent): void }) {
  const { labels } = page;
  const open = () => send({ type: 'OpenSignatureDialog', page: page.id });
  return (
    <div className="plain-row signature-row">
      <button type="button" className="row-activate" onClick={open}>
        <span className="row-text">
          <span className="row-title">{labels.signature}</span>
          <span className="row-detail">{page.signature}</span>
        </span>
      </button>
      <button type="button" className="row-button" aria-label={labels.edit} title={labels.edit} onClick={open}>
        <Icon name="edit" />
      </button>
    </div>
  );
}

/** GNOME's From addresses group: the sender switch, the catch-all domains,
 * the account's extra addresses (a click edits one, the button deletes it at
 * once) and "Add Address". */
// eslint-disable-next-line max-lines-per-function
function FromAddresses({
  page,
  catchAll,
  onCatchAll,
  helpLabel,
  send,
}: {
  page: AccountSettingsDto;
  catchAll: string;
  onCatchAll(value: string): void;
  helpLabel: string;
  send(intent: Intent): void;
}) {
  const { id, labels } = page;
  return (
    <section className="prefs-group">
      {/* GNOME's "?" on From addresses (Phase 4 open item 9). */}
      <div className="prefs-group-header">
        <h3 className="prefs-group-title">{labels.from_addresses}</h3>
        <GroupHelp topic="identities" label={helpLabel} send={send} />
      </div>
      <p className="prefs-group-detail">{labels.from_addresses_detail}</p>
      <div className="boxed-list">
        <SwitchRow
          title={labels.same_domain_sender}
          detail={labels.same_domain_sender_detail}
          on={page.same_domain_sender}
          onToggle={(on) => send({ type: 'EditFromAddresses', page: id, change: { field: 'same_domain_sender', on } })}
        />
        <div title={labels.catch_all_tooltip}>
          <EntryRow title={labels.catch_all} value={catchAll} onChange={onCatchAll} />
        </div>
        {page.from_addresses.map((address) => (
          <div key={address.identity} className="plain-row from-address">
            <button
              type="button"
              className="row-activate"
              aria-label={address.label}
              onClick={() => send({ type: 'OpenIdentityDialog', page: id, identity: address.identity })}
            >
              <span className="row-text">
                <span className="row-title">{address.email}</span>
                {address.name && <span className="row-detail">{address.name}</span>}
              </span>
            </button>
            <button
              type="button"
              className="row-button"
              aria-label={labels.delete}
              title={labels.delete}
              onClick={() => send({ type: 'DeleteIdentity', page: id, identity: address.identity })}
            >
              <Icon name="removeRow" />
            </button>
          </div>
        ))}
        <button
          type="button"
          className="button-row add-address"
          onClick={() => send({ type: 'OpenIdentityDialog', page: id, identity: null })}
        >
          <Icon name="add" />
          {labels.add_address}
        </button>
      </div>
    </section>
  );
}

/** "Photo": choose a picture in the system's dialog; the clear button takes
 * it away again. */
function PhotoRow({ page, send, onClear }: { page: AccountSettingsDto; send(intent: Intent): void; onClear(): void }) {
  const { labels } = page;
  return (
    <div className="plain-row photo-row">
      <button type="button" className="row-activate" onClick={() => send({ type: 'PickAvatar', page: page.id })}>
        <span className="row-text">
          <span className="row-title">{labels.photo}</span>
          <span className="row-detail">{labels.photo_detail}</span>
        </span>
      </button>
      {page.has_photo && (
        <button type="button" className="row-button" aria-label={labels.remove_photo} title={labels.remove_photo} onClick={onClear}>
          <Icon name="clear" />
        </button>
      )}
    </div>
  );
}
