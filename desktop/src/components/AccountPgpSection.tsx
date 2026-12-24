// The OpenPGP group of the account page (GNOME 82 and 96), between
// Authentication and Save. Every word and every rule is Rust's: which rows
// show, which are off, what the key says. This only draws them and sends
// `Pgp` intents.
import type { AccountPgpDto } from '../bindings/AccountPgpDto';
import type { Intent } from '../bindings/Intent';
import { ConfirmDialog } from './ConfirmDialog';
import { Icon, type IconName } from './Icon';
import { PassphraseDialog } from './PassphraseDialog';
import { GroupHelp } from './PreferencesTabs';
import { SwitchRow } from './rows';

interface Props {
  /** The Preferences page the group is on. */
  page: number;
  pgp: AccountPgpDto;
  /** "Show password", for the eye in the passphrase dialogs. */
  peekLabel: string;
  /** "Help", for the group's "?" button. */
  helpLabel: string;
  /** Sends in order (the window's queue). */
  send(intent: Intent): void;
}

// eslint-disable-next-line max-lines-per-function
export function AccountPgpSection({ page, pgp, peekLabel, helpLabel, send }: Props) {
  const { labels } = pgp;
  const act = (action: Extract<Intent, { type: 'Pgp' }>['action']) => send({ type: 'Pgp', page, action });
  return (
    <section className="prefs-group">
      <div className="prefs-group-header">
        <h3 className="prefs-group-title">{labels.title}</h3>
        <GroupHelp topic="openpgp" label={helpLabel} send={send} />
      </div>
      <p className="prefs-group-detail">{labels.description}</p>
      <div className="boxed-list">
        <div className="plain-row">
          <span className="row-text">
            <span className="row-title">{labels.key_title}</span>
            <span className="row-detail pgp-key-detail">{pgp.key_subtitle}</span>
          </span>
        </div>
        <SwitchRow
          title={labels.sign_title}
          detail={labels.sign_subtitle}
          on={pgp.sign_outgoing}
          disabled={!pgp.can_sign_outgoing}
          onToggle={(on) => act({ kind: 'set_sign_outgoing', on })}
        />
        {pgp.can_generate && (
          <>
            <KeyRow
              icon="gears"
              title={labels.generate_title}
              detail={labels.generate_subtitle}
              onPress={() => act({ kind: 'ask_generate' })}
            />
            <KeyRow
              icon="folderOpen"
              title={labels.import_title}
              detail={labels.import_subtitle}
              onPress={() => act({ kind: 'pick_key_file' })}
            />
          </>
        )}
        <KeyRow
          icon="copy"
          title={labels.export_title}
          detail={labels.export_subtitle}
          disabled={!pgp.can_export}
          onPress={() => act({ kind: 'export' })}
        />
        <button
          type="button"
          className="button-row destructive"
          disabled={!pgp.can_remove}
          onClick={() => act({ kind: 'ask_remove' })}
        >
          {labels.remove_title}
        </button>
      </div>
      {pgp.dialog && <PassphraseDialog key={pgp.dialog.id} page={page} dialog={pgp.dialog} peekLabel={peekLabel} send={send} />}
      {pgp.remove_question && (
        <ConfirmDialog
          key={`remove-key-${pgp.remove_question.id}`}
          confirm={pgp.remove_question}
          onAnswer={(accept) =>
            act({
              kind: 'answer_remove',
              question: pgp.remove_question?.id ?? 0,
              answer: accept ? 'remove' : 'cancel',
            })
          }
        />
      )}
    </section>
  );
}

/** A row that does something when pressed, with its icon in front. */
function KeyRow({
  icon,
  title,
  detail,
  disabled = false,
  onPress,
}: {
  icon: IconName;
  title: string;
  detail: string;
  disabled?: boolean;
  onPress(): void;
}) {
  return (
    <button type="button" className="action-row key-row" disabled={disabled} onClick={onPress}>
      <Icon name={icon} />
      <span className="row-text">
        <span className="row-title">{title}</span>
        <span className="row-detail">{detail}</span>
      </span>
    </button>
  );
}
