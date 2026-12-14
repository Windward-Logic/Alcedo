import { useEffect, useState } from 'react';

import type { CodeBoxDto } from '../bindings/CodeBoxDto';
import type { Intent } from '../bindings/Intent';
import { t } from '../i18n/t';
import { Icon } from './Icon';
import './ReaderExtras.css';

/** How long "Copied" shows, as in GNOME. */
export const COPIED_MS = 2000;

interface Props {
  code: CodeBoxDto;
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The verification-code box. Rust found the code and says how to show it;
 * Copy asks Rust, which puts it on the clipboard and says "Code copied" (or
 * moves the mail to Trash, as the setting says). */
export function OtpBanner({ code, message, send }: Props) {
  /** Which code was copied; another message's or code starts fresh. */
  const [copiedFor, setCopiedFor] = useState<string | null>(null);
  const shown = `${message}|${code.text}`;
  const copied = copiedFor === shown;
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopiedFor(null), COPIED_MS);
    return () => clearTimeout(timer);
  }, [copied]);

  const copy = () => {
    if (copied) return;
    send({ type: 'Message', id: message, action: { kind: 'copy_code' } });
    setCopiedFor(shown);
  };
  return (
    <div className={`otp-banner${copied ? ' copied' : ''}`} role="group" aria-label={t('Verification code')}>
      <Icon name="password" />
      <div className="otp-labels">
        <div className="otp-title">{t('Verification code')}</div>
        {/* A click on the code copies it too, as in GNOME; the button is the keyboard's way. */}
        <div className="otp-code" onClick={copy}>
          {code.text}
        </div>
      </div>
      <button
        type="button"
        className="otp-copy"
        title={t('Copy verification code to clipboard')}
        disabled={copied}
        onClick={copy}
      >
        {copied ? t('Copied') : code.copy_label}
      </button>
    </div>
  );
}
