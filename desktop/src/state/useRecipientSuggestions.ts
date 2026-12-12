// What a recipient field offers for the text typed in it. Rust picks and
// writes the suggestions; this only asks, remembers the marked one and says
// which keys the list takes (as GNOME's `recipient_row.rs` does).
import { type KeyboardEvent, useEffect, useState } from 'react';

import type { RecipientSuggestionDto } from '../bindings/RecipientSuggestionDto';
import { useIpc } from '../ipc/context';

export interface RecipientSuggestions {
  /** Empty while the list is closed. */
  items: RecipientSuggestionDto[];
  /** The marked item, or -1. */
  highlighted: number;
  pick(index: number): void;
  /** True when the key was the list's. */
  onKey(event: KeyboardEvent): boolean;
}

const NONE: RecipientSuggestionDto[] = [];

/** The keys that take the marked suggestion. Tab goes on to the next field
 * afterwards, as in GNOME. */
const PICKING_KEYS = ['Enter', 'Tab', ',', ';'];

export function useRecipientSuggestions(
  text: string,
  isFocused: boolean,
  onPick: (picked: RecipientSuggestionDto) => void,
): RecipientSuggestions {
  const ipc = useIpc();
  const asked = text.trim();
  const [answer, setAnswer] = useState({ asked: '', items: NONE });
  const [dismissed, setDismissed] = useState('');
  const [highlighted, setHighlighted] = useState(-1);
  // Escape closes the list for this text only: typing on brings it back.
  if (dismissed !== '' && dismissed !== asked) setDismissed('');

  useEffect(() => {
    if (!isFocused || asked === '') return;
    let isStale = false;
    ipc
      .recipientSuggestions(asked)
      .then((items) => {
        if (isStale) return;
        setAnswer({ asked, items });
        setHighlighted(-1);
      })
      .catch((error: unknown) => console.debug('recipient suggestions failed', error));
    return () => {
      isStale = true;
    };
  }, [ipc, asked, isFocused]);

  const isShown = isFocused && asked !== '' && dismissed !== asked;
  // The last answer stays up while the next is on its way, so the list does
  // not blink; it can only be picked from once it is the answer to this text.
  const items = isShown ? answer.items : NONE;
  const isCurrent = answer.asked === asked;

  const pick = (index: number) => {
    const picked = items[index];
    if (picked && isCurrent) onPick(picked);
  };

  const onKey = (event: KeyboardEvent) => {
    if (items.length === 0 || event.nativeEvent.isComposing) return false;
    if (event.key === 'Escape') setDismissed(asked);
    else if (event.key === 'ArrowDown') setHighlighted(Math.min(highlighted + 1, items.length - 1));
    else if (event.key === 'ArrowUp') setHighlighted(Math.max(highlighted - 1, -1));
    else if (highlighted >= 0 && isCurrent && PICKING_KEYS.includes(event.key) && !event.shiftKey) {
      pick(highlighted);
      if (event.key === 'Tab') return true;
    } else return false;
    event.preventDefault();
    return true;
  };

  return { items, highlighted, pick, onKey };
}
