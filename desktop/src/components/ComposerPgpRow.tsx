import type { ComposerChange } from '../bindings/ComposerChange';
import type { ComposerPgpDto } from '../bindings/ComposerPgpDto';
import { Icon } from './Icon';

interface Props {
  pgp: ComposerPgpDto;
  change(edit: ComposerChange): void;
}

/** The Sign and Encrypt switches and what is missing for Encrypt (GNOME 91).
 * Present while the From account has its own key, or Encrypt is on without
 * one (so it can be turned off). Rust decides what each
 * switch does: Encrypt is off while a recipient has no key, and the note
 * says who; Send uses what is shown here. */
export function ComposerPgpRow({ pgp, change }: Props) {
  return (
    <div className="composer-pgp" role="group">
      <button
        type="button"
        className="composer-button composer-pgp-toggle"
        aria-pressed={pgp.sign}
        aria-label={pgp.sign_label}
        title={pgp.sign_label}
        onClick={() => change({ field: 'sign', on: !pgp.sign })}
      >
        <Icon name="certificate" />
      </button>
      <button
        type="button"
        className="composer-button composer-pgp-toggle"
        aria-pressed={pgp.encrypt}
        aria-label={pgp.encrypt_label}
        title={pgp.encrypt_label}
        disabled={!pgp.can_encrypt}
        onClick={() => change({ field: 'encrypt', on: !pgp.encrypt })}
      >
        <Icon name="lock" />
      </button>
      {pgp.note && (
        <span className="composer-pgp-note" role="status">
          {pgp.note}
        </span>
      )}
      {pgp.disclosure.map((line) => (
        <span key={line} className="composer-pgp-note" role="status">
          {line}
        </span>
      ))}
    </div>
  );
}
