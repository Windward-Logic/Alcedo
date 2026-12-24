// One of To, Cc and Bcc: the recipients as chips, then a box for the next one.
// Rust owns the chips (what is an address, what is a repeat); this draws them
// and tells Rust what the user did. What is typed in the box is Rust's too
// until it becomes a chip, so a discard or a reload loses nothing.
import { type ClipboardEvent, type KeyboardEvent, type RefObject, useState } from 'react';
import { createPortal } from 'react-dom';

import type { RecipientDto } from '../bindings/RecipientDto';
import type { RecipientPickerItemDto } from '../bindings/RecipientPickerItemDto';
import type { RecipientSuggestionDto } from '../bindings/RecipientSuggestionDto';
import { t } from '../i18n/t';
import { useRecipientSuggestions } from '../state/useRecipientSuggestions';
import { Icon } from './Icon';
import { RecipientPickerDialog } from './RecipientPickerDialog';

/** What the user can do to the chips; each is an intent for this field. */
export interface RecipientActions {
  /** What is typed becomes chips. */
  commit(): void;
  /** Add the addresses in `text`; what was typed is replaced by them. */
  add(text: string): void;
  addGroup(group: number): void;
  remove(text: string): void;
  /** Take a chip back into the box. */
  edit(text: string): void;
}

interface Props {
  label: string;
  /** Names the list of suggestions, one list per field. */
  id: string;
  chips: RecipientDto[];
  /** What is typed after the chips. */
  text: string;
  inputRef: RefObject<HTMLInputElement | null>;
  /** The user typed. */
  onType(value: string): void;
  /** The typed text went to Rust as chips: empty the box. */
  onClear(): void;
  actions: RecipientActions;
}

/** A quote that is still open: a comma then belongs to the name. */
const hasOpenQuote = (text: string) => (text.match(/"/g) ?? []).length % 2 === 1;

// eslint-disable-next-line max-lines-per-function
export function RecipientField({ label, id, chips, text, inputRef, onType, onClear, actions }: Props) {
  const [isFocused, setFocused] = useState(false);
  const [isPicking, setPicking] = useState(false);
  const listId = `recipient-suggestions-${id}`;

  const commit = () => {
    if (text.trim() === '') return;
    actions.commit();
    onClear();
  };
  const addText = (value: string) => {
    actions.add(value);
    onClear();
  };
  const pickSuggestion = (picked: RecipientSuggestionDto) => {
    if (picked.kind.type === 'group') actions.addGroup(picked.kind.group);
    else actions.add(picked.kind.text);
    onClear();
  };
  const suggestions = useRecipientSuggestions(text, isFocused, pickSuggestion);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (suggestions.onKey(event) || event.nativeEvent.isComposing) return;
    const { key } = event;
    if ((key === ',' || key === ';') && !hasOpenQuote(text)) {
      event.preventDefault();
      commit();
    } else if (key === 'Enter') {
      if (text.trim() === '') return;
      event.preventDefault();
      commit();
    } else if (key === 'Tab' && !event.shiftKey) {
      // The default goes on to the next field.
      commit();
    } else if (key === 'Backspace' && text === '' && chips.length > 0) {
      event.preventDefault();
      actions.remove(chips.at(-1)?.text ?? '');
    }
  };

  // A list of addresses pasted in one go becomes chips at once.
  const onPaste = (event: ClipboardEvent<HTMLInputElement>) => {
    const pasted = event.clipboardData.getData('text');
    if (!/[,;\n\r]/.test(pasted)) return;
    event.preventDefault();
    const input = event.currentTarget;
    const start = input.selectionStart ?? text.length;
    const end = input.selectionEnd ?? start;
    addText(text.slice(0, start) + pasted + text.slice(end));
  };

  const answerPicker = (picked: RecipientPickerItemDto[] | null) => {
    setPicking(false);
    for (const item of picked ?? []) {
      if (item.kind.type === 'group') actions.addGroup(item.kind.group);
      else actions.add(item.kind.text);
    }
    // The dialog gave the keyboard back to the person button; the box is
    // where the next address is typed.
    inputRef.current?.focus();
  };

  const focusBox = () => inputRef.current?.focus();
  const isOpen = suggestions.items.length > 0;

  return (
    <div className="composer-field recipient-field" data-field={id} onClick={(event) => event.target === event.currentTarget && focusBox()}>
      <span className="composer-label" aria-hidden>
        {label}
      </span>
      <div className="recipient-box" onClick={(event) => event.target === event.currentTarget && focusBox()}>
        {chips.map((chip) => (
          <Chip
            key={chip.text}
            chip={chip}
            onEdit={() => {
              actions.edit(chip.text);
              focusBox();
            }}
            onRemove={() => {
              actions.remove(chip.text);
              focusBox();
            }}
          />
        ))}
        <input
          ref={inputRef}
          role="combobox"
          aria-label={label}
          aria-autocomplete="list"
          aria-expanded={isOpen}
          aria-controls={isOpen ? listId : undefined}
          aria-activedescendant={suggestions.highlighted >= 0 ? `${listId}-${suggestions.highlighted}` : undefined}
          value={text}
          placeholder={chips.length === 0 ? t('Name or email') : undefined}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => onType(event.target.value)}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          onFocus={() => setFocused(true)}
          onBlur={() => {
            setFocused(false);
            commit();
          }}
        />
        <button type="button" className="recipient-picker-button" aria-label={t('Choose recipients')} title={t('Choose recipients')} onClick={() => setPicking(true)}>
          <Icon name="person" />
        </button>
        {isOpen && <Suggestions id={listId} label={label} items={suggestions.items} highlighted={suggestions.highlighted} onPick={suggestions.pick} />}
      </div>
      {/* Outside the field: the field's own input and label styles must not reach the dialog. */}
      {isPicking && createPortal(<RecipientPickerDialog field={label} onAnswer={answerPicker} />, document.body)}
    </div>
  );
}

interface ChipProps {
  chip: RecipientDto;
  onEdit(): void;
  onRemove(): void;
}

/** A recipient. Enter or a double click takes it back into the box; Delete
 * removes it; the arrows move along the row. */
function Chip({ chip, onEdit, onRemove }: ChipProps) {
  const move = (from: HTMLElement, step: 'previousElementSibling' | 'nextElementSibling') => {
    const next = from.closest('.recipient-chip')?.[step];
    next?.querySelector<HTMLElement>('.recipient-chip-name')?.focus();
    if (next instanceof HTMLInputElement) next.focus();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === 'Enter') onEdit();
    else if (event.key === 'Delete' || event.key === 'Backspace') onRemove();
    else if (event.key === 'ArrowLeft') move(event.currentTarget, 'previousElementSibling');
    else if (event.key === 'ArrowRight') move(event.currentTarget, 'nextElementSibling');
    else return;
    event.preventDefault();
  };
  const name = chip.is_valid ? t('{label}, recipient', { label: chip.label }) : t('{label}, not a valid address', { label: chip.label });
  return (
    <span className={chip.is_valid ? 'recipient-chip' : 'recipient-chip is-invalid'} title={chip.is_valid ? (chip.tooltip ?? undefined) : t('Invalid address')}>
      <button type="button" className="recipient-chip-name" aria-label={name} onDoubleClick={onEdit} onKeyDown={onKeyDown}>
        {chip.label}
      </button>
      <button type="button" className="recipient-chip-remove" aria-label={t('Remove {recipient}', { recipient: chip.label })} onClick={onRemove}>
        <Icon name="close" />
      </button>
    </span>
  );
}

interface SuggestionsProps {
  id: string;
  label: string;
  items: RecipientSuggestionDto[];
  highlighted: number;
  onPick(index: number): void;
}

/** The list under the box. The box keeps the keyboard. */
function Suggestions({ id, label, items, highlighted, onPick }: SuggestionsProps) {
  return (
    <ul id={id} className="recipient-suggestions" role="listbox" aria-label={t('{field} suggestions', { field: label })}>
      {items.map((item, index) => (
        <li
          key={index}
          id={`${id}-${index}`}
          role="option"
          aria-selected={index === highlighted}
          // Pressing must not take the focus, which would close the list.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onPick(index)}
        >
          <Icon name={item.kind.type === 'group' ? 'group' : 'contacts'} />
          <span className="suggestion-text">
            <span>{item.label.map((part, at) => (part.matched ? <b key={at}>{part.text}</b> : <span key={at}>{part.text}</span>))}</span>
            {item.subtitle && <span className="suggestion-subtitle">{item.subtitle}</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}
