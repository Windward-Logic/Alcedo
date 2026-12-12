// The bar over the list while several messages are selected: how many, and
// the buttons that act on all of them. Rust says what each button is, whether
// it can be pressed, and whether it is on, off or half on.
import type { HeaderButtonDto } from '../bindings/HeaderButtonDto';
import type { SelectionBarDto } from '../bindings/SelectionBarDto';
import type { SelectionToggleDto } from '../bindings/SelectionToggleDto';
import { Icon } from './Icon';

interface Props {
  bar: SelectionBarDto;
  onRun(action: string): void;
}

function IconButton({ button, onRun }: { button: HeaderButtonDto; onRun(action: string): void }) {
  return (
    <button
      type="button"
      className="sel-button"
      aria-label={button.label}
      title={button.tooltip}
      disabled={!button.enabled}
      onClick={() => onRun(button.action)}
    >
      <Icon name={button.icon} />
    </button>
  );
}

function ToggleButton({ toggle, onRun }: { toggle: SelectionToggleDto; onRun(action: string): void }) {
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

export function SelectionBar({ bar, onRun }: Props) {
  return (
    <div className="selection-bar" role="toolbar" aria-labelledby="selection-count">
      <span id="selection-count" className="selection-count" aria-live="polite">
        {bar.label}
      </span>
      <ToggleButton toggle={bar.read} onRun={onRun} />
      <ToggleButton toggle={bar.star} onRun={onRun} />
      <IconButton button={bar.archive} onRun={onRun} />
      <IconButton button={bar.delete} onRun={onRun} />
      <button
        type="button"
        className="sel-button sel-label"
        title={bar.select_all.tooltip}
        disabled={!bar.select_all.enabled}
        onClick={() => onRun(bar.select_all.action)}
      >
        {bar.select_all.label}
      </button>
    </div>
  );
}
