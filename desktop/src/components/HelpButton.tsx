import type { HelpTopic } from '../bindings/HelpTopic';
import type { Intent } from '../bindings/Intent';
import { Icon } from './Icon';

/** GNOME's flat round "?" (`help::help_button`): opens the help window at
 * `topic`. The window is Rust's; this only asks for it. */
export function HelpButton({
  topic,
  label,
  className,
  send,
}: {
  topic: HelpTopic;
  /** "Help", in the user's language. */
  label: string;
  className?: string;
  send(intent: Intent): unknown;
}) {
  return (
    <button
      type="button"
      className={className ? `flat-round ${className}` : 'flat-round'}
      aria-label={label}
      title={label}
      data-help-topic={topic}
      onClick={() => send({ type: 'OpenHelp', topic })}
    >
      <Icon name="help" />
    </button>
  );
}
