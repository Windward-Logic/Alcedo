import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { AccountPgpDto } from '../bindings/AccountPgpDto';
import type { ComposerPgpDto } from '../bindings/ComposerPgpDto';
import type { PassphraseDialogDto } from '../bindings/PassphraseDialogDto';
import type { PgpBannerDto } from '../bindings/PgpBannerDto';
import { AccountPgpSection } from './AccountPgpSection';
import { ComposeOptionsMenu } from './ComposeOptionsMenu';
import { ComposerPgpRow } from './ComposerPgpRow';
import { PgpBanner } from './PgpBanner';

const MESSAGE = 7;
// A distinctive test value: none of these tests may ever see it come back out.
const SECRET = 'test-only-phrase-7.5-9b2f';

// Rust's words, German in this session: the components must not draw their own.
const banner = (over: Partial<PgpBannerDto> = {}): PgpBannerDto => ({
  kind: 'status',
  title: 'Signiert von jordan@example.com. Die Signatur ist gültig.',
  is_warning: false,
  details_label: 'Details anzeigen',
  accept_label: null,
  details: null,
  ...over,
});

describe('PgpBanner', () => {
  it('draws the words Rust sent and asks for the details with the message id', async () => {
    const send = vi.fn();
    render(<PgpBanner banner={banner()} message={MESSAGE} send={send} />);
    expect(screen.getByText('Signiert von jordan@example.com. Die Signatur ist gültig.')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Details anzeigen' }));
    expect(send).toHaveBeenCalledWith({ type: 'Message', id: MESSAGE, action: { kind: 'show_pgp_details' } });
  });

  it('shows no buttons Rust did not offer, and a warning looks like one', () => {
    const { container } = render(
      <PgpBanner banner={banner({ is_warning: true, details_label: null })} message={MESSAGE} send={vi.fn()} />,
    );
    expect(screen.queryByRole('button')).toBeNull();
    expect(container.querySelector('.pgp-banner')).toHaveClass('warning');
  });

  it('"Use key" sends only the message id, never the key', async () => {
    const send = vi.fn();
    render(<PgpBanner banner={banner({ kind: 'autocrypt_offer', accept_label: 'Schlüssel verwenden', details_label: null })} message={MESSAGE} send={send} />);
    await userEvent.click(screen.getByRole('button', { name: 'Schlüssel verwenden' }));
    expect(send).toHaveBeenCalledWith({ type: 'Message', id: MESSAGE, action: { kind: 'accept_autocrypt' } });
  });

  it('shows the details dialog Rust opened as text, and Close and Escape close it', async () => {
    const send = vi.fn();
    const details = {
      title: 'OpenPGP-Details',
      verdict_label: 'Urteil',
      verdict: 'Gültige Signatur',
      signer_label: 'Unterzeichner',
      signer: '<b>jordan</b>@example.com',
      fingerprint_label: 'Fingerabdruck',
      fingerprint: '5160 e551',
      close_label: 'Schließen',
    };
    render(<PgpBanner banner={banner({ details })} message={MESSAGE} send={send} />);
    expect(screen.getByRole('alertdialog', { name: 'OpenPGP-Details' })).toBeInTheDocument();
    // Text only: the key's own words are never taken as markup.
    expect(screen.getByText('<b>jordan</b>@example.com')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    await userEvent.keyboard('{Escape}');
    const close = { type: 'Message', id: MESSAGE, action: { kind: 'close_pgp_details' } };
    expect(send).toHaveBeenNthCalledWith(1, close);
    expect(send).toHaveBeenNthCalledWith(2, close);
  });
});

const dialog = (over: Partial<PassphraseDialogDto> = {}): PassphraseDialogDto => ({
  id: 4,
  kind: 'generate',
  title: 'Passphrase wählen',
  body: 'Verwende eine starke Passphrase.',
  passphrase_label: 'Passphrase',
  confirm_label: 'Passphrase bestätigen',
  accept_label: 'Weiter',
  cancel_label: 'Abbrechen',
  error: null,
  ...over,
});

const pgp = (over: Partial<AccountPgpDto> = {}): AccountPgpDto => ({
  labels: {
    title: 'OpenPGP',
    description: 'Mit OpenPGP signieren und verschlüsseln.',
    key_title: 'OpenPGP-Schlüssel',
    sign_title: 'Ausgehende Post signieren',
    sign_subtitle: 'Signatur anhängen',
    generate_title: 'Schlüssel erzeugen',
    generate_subtitle: 'Neuen Schlüssel erstellen',
    import_title: 'Schlüssel importieren',
    import_subtitle: 'Aus einer Datei',
    export_title: 'Öffentlichen Schlüssel exportieren',
    export_subtitle: 'In die Zwischenablage',
    remove_title: 'OpenPGP-Schlüssel entfernen',
  },
  has_key: false,
  key_subtitle: 'Kein Schlüssel für dieses Konto',
  sign_outgoing: false,
  can_sign_outgoing: false,
  can_generate: true,
  can_export: false,
  can_remove: false,
  dialog: null,
  remove_question: null,
  ...over,
});

const section = (dto: AccountPgpDto, send = vi.fn()) => {
  render(<AccountPgpSection page={3} pgp={dto} peekLabel="Passwort zeigen" helpLabel="Hilfe" send={send} />);
  return send;
};

describe('AccountPgpSection', () => {
  it('without a key offers Generate and Import, and leaves Export, Remove and Sign off', () => {
    section(pgp());
    expect(screen.getByRole('button', { name: /Schlüssel erzeugen/ })).toBeEnabled();
    expect(screen.getByRole('button', { name: /Schlüssel importieren/ })).toBeEnabled();
    expect(screen.getByRole('button', { name: /Öffentlichen Schlüssel exportieren/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'OpenPGP-Schlüssel entfernen' })).toBeDisabled();
    expect(screen.getByRole('switch', { name: 'Ausgehende Post signieren' })).toBeDisabled();
    expect(screen.getByText('Kein Schlüssel für dieses Konto')).toBeInTheDocument();
  });

  it('with a key hides Generate and Import and sends the rows as intents of its page', async () => {
    const send = section(pgp({ has_key: true, can_generate: false, can_export: true, can_remove: true, can_sign_outgoing: true }));
    expect(screen.queryByRole('button', { name: /Schlüssel erzeugen/ })).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /Öffentlichen Schlüssel exportieren/ }));
    await userEvent.click(screen.getByRole('switch', { name: 'Ausgehende Post signieren' }));
    await userEvent.click(screen.getByRole('button', { name: 'OpenPGP-Schlüssel entfernen' }));
    expect(send.mock.calls.map(([intent]) => intent)).toEqual([
      { type: 'Pgp', page: 3, action: { kind: 'export' } },
      { type: 'Pgp', page: 3, action: { kind: 'set_sign_outgoing', on: true } },
      { type: 'Pgp', page: 3, action: { kind: 'ask_remove' } },
    ]);
  });

  it('opens the group help at the OpenPGP topic', async () => {
    const send = section(pgp());
    await userEvent.click(screen.getByRole('button', { name: 'Hilfe' }));
    expect(send).toHaveBeenCalledWith({ type: 'OpenHelp', topic: 'openpgp' });
  });

  it('answers the remove question by its number; Cancel is the default', async () => {
    const question = { id: 9, title: 'OpenPGP-Schlüssel entfernen?', body: 'Das geht nicht rückgängig.', detail: null, accept_label: 'Entfernen', cancel_label: 'Abbrechen', other_label: null, is_destructive: true, date: null };
    const send = section(pgp({ has_key: true, can_remove: true, remove_question: question as AccountPgpDto['remove_question'] }));
    expect(screen.getByRole('button', { name: 'Abbrechen' })).toHaveFocus();
    await userEvent.click(screen.getByRole('button', { name: 'Entfernen' }));
    expect(send).toHaveBeenCalledWith({ type: 'Pgp', page: 3, action: { kind: 'answer_remove', question: 9, answer: 'remove' } });
  });

  it('sends the typed passphrases once, with Continue, in the dialog Rust opened', async () => {
    const send = section(pgp({ dialog: dialog() }));
    const fields = screen.getAllByPlaceholderText(/Passphrase/);
    expect(fields[0]).toHaveAttribute('type', 'password');
    await userEvent.type(fields[0], SECRET);
    await userEvent.type(fields[1], SECRET);
    // Nothing goes out while typing.
    expect(send).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', { name: 'Weiter' }));
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith({
      type: 'Pgp',
      page: 3,
      action: { kind: 'generate', dialog: 4, passphrase: SECRET, confirm: SECRET },
    });
  });

  it('shows Rust\'s reason and keeps what was typed while the dialog stays open', async () => {
    const send = vi.fn();
    const view = render(<AccountPgpSection page={3} pgp={pgp({ dialog: dialog() })} peekLabel="x" helpLabel="Hilfe" send={send} />);
    await userEvent.type(screen.getAllByPlaceholderText(/Passphrase/)[0], 'abc');
    view.rerender(
      <AccountPgpSection page={3} pgp={pgp({ dialog: dialog({ error: 'Die Passphrasen stimmen nicht überein.' }) })} peekLabel="x" helpLabel="Hilfe" send={send} />,
    );
    expect(screen.getByRole('alert')).toHaveTextContent('Die Passphrasen stimmen nicht überein.');
    expect(screen.getAllByPlaceholderText(/Passphrase/)[0]).toHaveValue('abc');
  });

  it('leaves no typed passphrase in the page once the dialog is gone', async () => {
    const send = vi.fn();
    const view = render(<AccountPgpSection page={3} pgp={pgp({ dialog: dialog() })} peekLabel="x" helpLabel="Hilfe" send={send} />);
    await userEvent.type(screen.getAllByPlaceholderText(/Passphrase/)[0], SECRET);
    view.rerender(<AccountPgpSection page={3} pgp={pgp({ has_key: true, can_generate: false })} peekLabel="x" helpLabel="Hilfe" send={send} />);
    expect(document.body.innerHTML).not.toContain(SECRET);
    // A dialog opened again starts empty.
    view.rerender(<AccountPgpSection page={3} pgp={pgp({ dialog: dialog({ id: 5 }) })} peekLabel="x" helpLabel="Hilfe" send={send} />);
    expect(screen.getAllByPlaceholderText(/Passphrase/)[0]).toHaveValue('');
  });

  it('the import dialog has one field and Escape cancels it', async () => {
    const send = section(pgp({ dialog: dialog({ kind: 'import', id: 6, confirm_label: null, title: 'Schlüssel importieren' }) }));
    expect(screen.getAllByPlaceholderText(/Passphrase/)).toHaveLength(1);
    await userEvent.keyboard('{Escape}');
    expect(send).toHaveBeenCalledWith({ type: 'Pgp', page: 3, action: { kind: 'cancel_dialog', dialog: 6 } });
  });
});

const switches = (over: Partial<ComposerPgpDto> = {}): ComposerPgpDto => ({
  sign: false,
  encrypt: false,
  can_encrypt: true,
  sign_label: 'Diese Nachricht signieren',
  encrypt_label: 'Diese Nachricht verschlüsseln',
  note: null,
  disclosure: [],
  ...over,
});

describe('ComposerPgpRow', () => {
  it('sends the switch the other way round, and draws only what Rust says', async () => {
    const change = vi.fn();
    render(<ComposerPgpRow pgp={switches({ sign: true })} change={change} />);
    expect(screen.getByRole('button', { name: 'Diese Nachricht signieren' })).toHaveAttribute('aria-pressed', 'true');
    await userEvent.click(screen.getByRole('button', { name: 'Diese Nachricht signieren' }));
    await userEvent.click(screen.getByRole('button', { name: 'Diese Nachricht verschlüsseln' }));
    expect(change.mock.calls).toEqual([[{ field: 'sign', on: false }], [{ field: 'encrypt', on: true }]]);
  });

  it('turns Encrypt off and says who has no key', () => {
    render(<ComposerPgpRow pgp={switches({ can_encrypt: false, note: 'Öffentliche Schlüssel fehlen für: x@y.z' })} change={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Diese Nachricht verschlüsseln' })).toBeDisabled();
    expect(screen.getByRole('status')).toHaveTextContent('Öffentliche Schlüssel fehlen für: x@y.z');
  });
});

describe('ComposeOptionsMenu', () => {
  it('holds Cc, Bcc, Open in New Window and Help, and each does its own thing', async () => {
    const send = vi.fn();
    const toggleCc = vi.fn();
    const toggleBcc = vi.fn();
    const popOut = vi.fn();
    render(<ComposeOptionsMenu showCc={false} showBcc onToggleCc={toggleCc} onToggleBcc={toggleBcc} onPopOut={popOut} send={send} />);
    const open = () => userEvent.click(screen.getByRole('button', { name: 'Compose Options' }));
    await open();
    expect(screen.getByRole('menuitemcheckbox', { name: 'Bcc' })).toHaveAttribute('aria-checked', 'true');
    await userEvent.click(screen.getByRole('menuitemcheckbox', { name: 'Cc' }));
    await open();
    await userEvent.click(screen.getByRole('menuitemcheckbox', { name: 'Bcc' }));
    await open();
    await userEvent.click(screen.getByRole('menuitem', { name: 'Open in New Window' }));
    await open();
    await userEvent.click(screen.getByRole('menuitem', { name: 'Help' }));
    expect(toggleCc).toHaveBeenCalledWith(true);
    expect(toggleBcc).toHaveBeenCalledWith(false);
    expect(popOut).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith({ type: 'OpenHelp', topic: 'compose' });
  });

  it('has no Open in New Window in a window of its own', async () => {
    render(<ComposeOptionsMenu showCc={false} showBcc={false} onToggleCc={vi.fn()} onToggleBcc={vi.fn()} send={vi.fn()} />);
    await userEvent.click(screen.getByRole('button', { name: 'Compose Options' }));
    expect(screen.queryByRole('menuitem', { name: 'Open in New Window' })).toBeNull();
  });
});
