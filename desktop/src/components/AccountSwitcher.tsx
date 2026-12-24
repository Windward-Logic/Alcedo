// GNOME's account picker (picker layout of the folder pane): a button with the
// current account's chip, name, a caption and its Inbox unread count; its
// popover lists every account (chip, name, "Sign-in required", unread, a
// warning, a check on the current one) and "Add Account". Rust says whether
// the pane uses it and which account is current; this only draws and sends
// `ChooseAccount`.
import { type KeyboardEvent, useRef, useState } from 'react';

import type { AccountDto } from '../bindings/AccountDto';
import type { AccountPickerDto } from '../bindings/AccountPickerDto';
import type { UnreadDto } from '../bindings/UnreadDto';
import { t } from '../i18n/t';
import { AccountChip } from './AccountChip';
import { Icon } from './Icon';
import './AccountSwitcher.css';

const CHIP_PX = 32;

interface Props {
  picker: AccountPickerDto;
  accounts: AccountDto[];
  unread: UnreadDto[];
  /** The accounts that must sign in again. */
  needsSignIn: string[];
  onChoose(account: string): void;
  onAddAccount(): void;
}

function Chip({ account }: { account: AccountDto }) {
  return (
    <AccountChip
      chip={{ text: account.avatar_text, accent: account.accent, photo_url: account.photo_url }}
      size={CHIP_PX}
    />
  );
}

function Unread({ count }: { count: number }) {
  if (count <= 0) return null;
  return (
    <span className="badge" aria-label={t('{n} unread', { n: count })}>
      {count}
    </span>
  );
}

// eslint-disable-next-line max-lines-per-function
export function AccountSwitcher({ picker, accounts, unread, needsSignIn, onChoose, onAddAccount }: Props) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const inboxUnread = (id: string) => unread.find((entry) => entry.account === id)?.inbox ?? 0;
  const current = accounts.find((account) => account.id === picker.current);
  const attention = picker.caption?.needs_attention ?? false;

  const close = (refocus: boolean) => {
    setOpen(false);
    if (refocus) button.current?.focus();
  };
  const onMenuKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
      return;
    }
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    const items = Array.from(menu.current?.querySelectorAll<HTMLElement>('button') ?? []);
    const at = items.indexOf(document.activeElement as HTMLElement);
    items[(at + step + items.length) % items.length]?.focus();
  };

  return (
    <div className="account-switcher">
      <button
        ref={button}
        type="button"
        className="switcher-button"
        aria-label={t('Switch account')}
        aria-haspopup="menu"
        aria-expanded={open}
        title={attention ? picker.caption?.text : (current?.email ?? t('Switch account'))}
        onClick={() => setOpen(!open)}
      >
        {current && <Chip account={current} />}
        <span className="switcher-text">
          <span className="switcher-name">{current?.label ?? t('Select account')}</span>
          {picker.caption && (
            <span className={'switcher-caption' + (attention ? ' attention' : '')}>{picker.caption.text}</span>
          )}
        </span>
        {attention && (
          <span className="account-warning" aria-hidden="true">
            <Icon name="warning" />
          </span>
        )}
        {current && <Unread count={inboxUnread(current.id)} />}
        <Icon name="chevronDown" />
      </button>
      {open && (
        <>
          <div className="switcher-dismiss" onMouseDown={() => close(false)} />
          <div
            ref={menu}
            className="switcher-menu"
            role="menu"
            aria-label={t('Switch account')}
            onKeyDown={onMenuKeyDown}
          >
            {accounts.map((account) => {
              const signIn = needsSignIn.includes(account.id);
              const isCurrent = account.id === picker.current;
              return (
                <button
                  key={account.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={isCurrent}
                  className="switcher-row"
                  title={account.email}
                  autoFocus={isCurrent}
                  onClick={() => {
                    close(true);
                    onChoose(account.id);
                  }}
                >
                  <Chip account={account} />
                  <span className="switcher-text">
                    <span className="switcher-name">{account.label}</span>
                    {signIn && <span className="switcher-caption attention">{t('Sign-in required')}</span>}
                  </span>
                  <Unread count={inboxUnread(account.id)} />
                  {signIn && (
                    <span className="account-warning" aria-hidden="true">
                      <Icon name="warning" />
                    </span>
                  )}
                  <span className="switcher-check" aria-hidden="true">
                    {isCurrent && <Icon name="check" />}
                  </span>
                </button>
              );
            })}
            {accounts.length > 0 && <hr className="switcher-separator" />}
            <button
              type="button"
              role="menuitem"
              className="switcher-row"
              onClick={() => {
                close(false);
                onAddAccount();
              }}
            >
              <Icon name="add" />
              <span className="switcher-name">{t('Add Account')}</span>
            </button>
          </div>
        </>
      )}
    </div>
  );
}
