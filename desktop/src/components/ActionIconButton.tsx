// Icon buttons for actions Rust describes: what each is called, whether it can
// be pressed, and whether it is on, off or half on.
import type { HeaderButtonDto } from '../bindings/HeaderButtonDto';
import type { SelectionToggleDto } from '../bindings/SelectionToggleDto';
import { Icon } from './Icon';

interface ButtonProps {
  button: HeaderButtonDto;
  className?: string;
  onRun(action: string): void;
}

export function ActionIconButton({ button, className = '', onRun }: ButtonProps) {
  return (
    <button
      type="button"
      className={`sel-button ${className}`}
      aria-label={button.label}
      title={button.tooltip}
      disabled={!button.enabled}
      onClick={() => onRun(button.action)}
    >
      <Icon name={button.icon} />
    </button>
  );
}

export function ActionToggleButton({ toggle, onRun }: { toggle: SelectionToggleDto; onRun(action: string): void }) {
  const { button, state } = toggle;
  return (
    <button
      type="button"
      className={'sel-button sel-toggle ' + state}
      aria-label={button.label}
      aria-pressed={state === 'mixed' ? 'mixed' : state === 'on'}
      title={button.tooltip}
      disabled={!button.enabled}
      onClick={() => onRun(button.action)}
    >
      <Icon name={button.icon} filled={state === 'on' && button.icon === 'star'} />
    </button>
  );
}
