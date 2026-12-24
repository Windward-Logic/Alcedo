// The rows of GNOME's preferences and dialogs (libadwaita's entry, password,
// spin, switch and combo rows) and a dialog's own toast, shared by the
// add-account dialog and the account page.
import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';

import type { DialogToastDto } from '../bindings/DialogToastDto';
import type { Intent } from '../bindings/Intent';
import { Icon } from './Icon';

/** How long a toast inside a dialog stays (libadwaita's default). */
const TOAST_MS = 5000;

/** Sends one intent after the other, so Add cannot overtake what was typed
 * just before it. The promise settles once Rust has taken this one. */
export function useInOrder(submit: (intent: Intent) => Promise<void>): (intent: Intent) => Promise<void> {
  const last = useRef(Promise.resolve());
  return useCallback(
    (intent: Intent) => {
      last.current = last.current
        .then(() => submit(intent))
        .catch((error: unknown) => console.debug('intent refused', intent.type, error));
      return last.current;
    },
    [submit],
  );
}

/** A port as typed; what is not a number is 0, which Rust refuses. */
export function portOf(text: string): number {
  const port = Number.parseInt(text, 10);
  return Number.isFinite(port) && port >= 0 ? port : 0;
}

export function EntryRow({
  title,
  value,
  error = false,
  disabled = false,
  inputRef,
  inputType = 'text',
  trailing,
  tooltip,
  onChange,
  onCommit,
}: {
  title: string;
  value: string;
  error?: boolean;
  /** Greyed out and not editable, as an insensitive GTK row. */
  disabled?: boolean;
  inputRef?: RefObject<HTMLInputElement | null>;
  inputType?: 'text' | 'password';
  trailing?: ReactNode;
  /** Shown when the pointer rests on the row. */
  tooltip?: string;
  onChange(value: string): void;
  /** Enter, or the field left (GNOME's entry row "activate" and focus out). */
  onCommit?(): void;
}) {
  return (
    <div
      className={'entry-row' + (value === '' ? '' : ' filled') + (error ? ' error' : '') + (disabled ? ' disabled' : '')}
      title={tooltip}
    >
      <label>
        <span className="entry-title">{title}</span>
        <input
          ref={inputRef}
          type={inputType}
          value={value}
          spellCheck={false}
          autoComplete="off"
          aria-invalid={error || undefined}
          disabled={disabled}
          onChange={(event) => onChange(event.target.value)}
          onKeyDown={
            onCommit &&
            ((event) => {
              if (event.key === 'Enter') onCommit();
            })
          }
          onBlur={onCommit}
        />
      </label>
      {trailing}
    </div>
  );
}

export function PasswordRow(props: {
  title: string;
  peekLabel: string;
  value: string;
  error: boolean;
  inputRef?: RefObject<HTMLInputElement | null>;
  onChange(value: string): void;
}) {
  const [peek, setPeek] = useState(false);
  const peekButton = (
    <button
      type="button"
      className="row-button"
      aria-label={props.peekLabel}
      title={props.peekLabel}
      aria-pressed={peek}
      onClick={() => setPeek((shown) => !shown)}
    >
      <Icon name="peek" />
    </button>
  );
  return <EntryRow {...props} inputType={peek ? 'text' : 'password'} trailing={peekButton} />;
}

export function SpinRow({
  title,
  value,
  error,
  onChange,
}: {
  title: string;
  value: string;
  error: boolean;
  onChange(value: string): void;
}) {
  const step = (by: number) => onChange(String(Math.min(65535, Math.max(1, portOf(value) + by))));
  return (
    <div className={'spin-row' + (error ? ' error' : '')}>
      <label>
        <span className="row-title">{title}</span>
        <input
          type="text"
          inputMode="numeric"
          value={value}
          aria-invalid={error || undefined}
          onChange={(event) => onChange(event.target.value.replace(/[^0-9]/g, ''))}
        />
      </label>
      <button type="button" className="row-button" aria-label="−" onClick={() => step(-1)}>
        <Icon name="minus" />
      </button>
      <button type="button" className="row-button" aria-label="+" onClick={() => step(1)}>
        <Icon name="add" />
      </button>
    </div>
  );
}

export function SwitchRow({
  title,
  detail,
  on,
  disabled = false,
  onToggle,
}: {
  title: string;
  detail: string;
  on: boolean;
  /** Greyed out and not pressable, as an insensitive GTK row. */
  disabled?: boolean;
  onToggle(on: boolean): void;
}) {
  return (
    <div className={'plain-row' + (disabled ? ' disabled' : '')}>
      <span className="row-text">
        <span className="row-title">{title}</span>
        <span className="row-detail">{detail}</span>
      </span>
      <button
        type="button"
        className="switch"
        role="switch"
        aria-checked={on}
        aria-label={title}
        disabled={disabled}
        onClick={() => onToggle(!on)}
      >
        <span className="switch-knob" />
      </button>
    </div>
  );
}

/** A row whose value is picked from a short list in a popover, as GNOME's
 * combo rows do. */
// eslint-disable-next-line max-lines-per-function
export function ChoiceRow<T extends string>({
  title,
  detail,
  value,
  options,
  error = false,
  onChoose,
}: {
  title: string;
  /** A line under the title, as a combo row's subtitle. */
  detail?: string;
  value: T;
  options: { value: T; label: string }[];
  error?: boolean;
  onChoose(value: T): void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [place, setPlace] = useState<CSSProperties>({ visibility: 'hidden' });
  const shown = options.find((option) => option.value === value)?.label ?? '';
  const shut = () => {
    setOpen(false);
    button.current?.focus();
  };
  const choose = (chosen: T) => {
    shut();
    if (chosen !== value) onChoose(chosen);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      shut();
    }
  };
  // In the list, arrows and Tab move between the choices; Tab does not leave
  // it (the dialog would take focus back to its first button).
  const onListKey = (event: KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1, Tab: event.shiftKey ? -1 : 1 }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    const choices = Array.from(list.current?.querySelectorAll('button') ?? []);
    const at = choices.indexOf(document.activeElement as HTMLButtonElement);
    choices[(at + step + choices.length) % choices.length]?.focus();
  };
  // Like a GTK popover, the list leaves the dialog: it lies on the window,
  // over its toasts, under the row or above it when the window ends. Keys
  // in it still reach this row (React passes them through the portal).
  useLayoutEffect(() => {
    if (!open) return;
    const placeList = () => {
      if (!button.current || !list.current) return;
      const row = button.current.getBoundingClientRect();
      const height = list.current.offsetHeight;
      const right = window.innerWidth - row.right + 8;
      const below = row.bottom - 4;
      setPlace(below + height <= window.innerHeight ? { top: below, right } : { top: Math.max(4, row.top + 4 - height), right });
    };
    placeList();
    list.current?.querySelector<HTMLElement>('[aria-selected="true"] button')?.focus({ preventScroll: true });
    window.addEventListener('resize', placeList);
    return () => window.removeEventListener('resize', placeList);
  }, [open]);
  return (
    <div className={'choice-row' + (error ? ' error' : '')} onKeyDown={onKeyDown}>
      <button
        type="button"
        className="choice-button"
        ref={button}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => {
          setPlace({ visibility: 'hidden' });
          setOpen(!open);
        }}
      >
        {detail ? (
          <span className="row-text">
            <span className="row-title">{title}</span>
            <span className="row-detail">{detail}</span>
          </span>
        ) : (
          <span className="row-title">{title}</span>
        )}
        <span className="choice-value">{shown}</span>
        <Icon name="chevronDown" />
      </button>
      {open &&
        createPortal(
          <>
            <div className="choice-dismiss" onMouseDown={shut} />
            <ul className="choice-popover" role="listbox" aria-label={title} ref={list} style={place} onKeyDown={onListKey}>
              {options.map((option) => (
                <li key={option.value} role="option" aria-selected={option.value === value}>
                  <button type="button" onClick={() => choose(option.value)}>
                    <span>{option.label}</span>
                    {option.value === value && <Icon name="check" />}
                  </button>
                </li>
              ))}
            </ul>
          </>,
          document.body,
        )}
    </div>
  );
}

/** The dialog's own toast: each new `number` shows for a few seconds. */
export function DialogToast({ toast }: { toast: DialogToastDto | null }) {
  const [hidden, setHidden] = useState<number | null>(null);
  const number = toast?.number ?? null;
  useEffect(() => {
    if (number === null) return;
    const timer = window.setTimeout(() => setHidden(number), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [number]);
  if (!toast || hidden === toast.number) return null;
  return (
    <div className="dialog-toast" role="status" key={toast.number}>
      {toast.text}
    </div>
  );
}
