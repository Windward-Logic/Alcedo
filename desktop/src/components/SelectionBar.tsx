// The bar over the list while several messages are selected: how many, and
// the buttons that act on all of them. Rust says what each button is, whether
// it can be pressed, and whether it is on, off or half on.
import type { SelectionBarDto } from '../bindings/SelectionBarDto';
import { ActionIconButton, ActionToggleButton } from './ActionIconButton';

interface Props {
  bar: SelectionBarDto;
  onRun(action: string): void;
}

export function SelectionBar({ bar, onRun }: Props) {
  return (
    <div className="selection-bar" role="toolbar" aria-labelledby="selection-count">
      <span id="selection-count" className="selection-count" aria-live="polite">
        {bar.label}
      </span>
      <ActionToggleButton toggle={bar.read} onRun={onRun} />
      <ActionToggleButton toggle={bar.star} onRun={onRun} />
      <ActionIconButton button={bar.archive} onRun={onRun} />
      <ActionIconButton button={bar.delete} onRun={onRun} />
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
