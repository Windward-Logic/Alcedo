// The icons at the end of the bar over a message, in GNOME's order: Message
// Options, Archive, Star, Delete and the reaction button. A message window has
// only the first and the last, as GNOME's does.
import type { Intent } from '../bindings/Intent';
import type { MessageActionsDto } from '../bindings/MessageActionsDto';
import type { ReaderDto } from '../bindings/ReaderDto';
import { t } from '../i18n/t';
import { ActionIconButton, ActionToggleButton } from './ActionIconButton';
import { ReactionButton } from './ReactionStrip';
import { ReaderOptionsMenu } from './ReaderOptionsMenu';

interface Props {
  reader: ReaderDto | null;
  actions?: { icons: MessageActionsDto; onRun(action: string): void } | null;
  send(intent: Intent): void;
}

export function ReaderActions({ reader, actions = null, send }: Props) {
  return (
    <div className="reader-actions" role="group" aria-label={t('Message')}>
      {reader && <ReaderOptionsMenu options={reader.extras.options} message={reader.id} send={send} />}
      {actions && (
        <>
          <ActionIconButton button={actions.icons.archive} onRun={actions.onRun} />
          <ActionToggleButton toggle={actions.icons.star} onRun={actions.onRun} />
          <ActionIconButton button={actions.icons.delete} onRun={actions.onRun} />
        </>
      )}
      {reader && <ReactionButton reactions={reader.extras.reactions} message={reader.id} send={send} />}
    </div>
  );
}
