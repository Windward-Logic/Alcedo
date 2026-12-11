// What the search field offers for the word at the cursor. Rust picks and
// writes the suggestions; this only asks, remembers the marked one and says
// which keys the list takes (as GNOME's `search_autocomplete.rs` does).
import { useEffect, useState, type KeyboardEvent } from 'react';

import type { SearchSuggestionDto } from '../bindings/SearchSuggestionDto';
import { useIpc } from '../ipc/context';

export interface Suggestions {
  /** Empty while the list is closed. */
  items: SearchSuggestionDto[];
  /** The marked item, or -1. */
  highlighted: number;
  pick(index: number): void;
  /** True when the key was the list's. */
  onKey(event: KeyboardEvent): boolean;
}

const NONE: SearchSuggestionDto[] = [];

export function useSearchSuggestions(
  text: string,
  cursor: number,
  isFocused: boolean,
  onPick: (picked: SearchSuggestionDto) => void,
): Suggestions {
  const ipc = useIpc();
  const asked = `${cursor} ${text}`;
  const [answer, setAnswer] = useState({ asked: '', items: NONE });
  const [dismissed, setDismissed] = useState('');
  const [highlighted, setHighlighted] = useState(-1);
  // Escape closes the list for this text only: typing on brings it back.
  if (dismissed !== '' && dismissed !== asked) setDismissed('');

  useEffect(() => {
    if (!isFocused || text === '') return;
    let isStale = false;
    ipc
      .searchSuggestions(text, cursor)
      .then((items) => {
        if (isStale) return;
        setAnswer({ asked, items });
        setHighlighted(-1);
      })
      .catch((error: unknown) => console.debug('search suggestions failed', error));
    return () => {
      isStale = true;
    };
  }, [ipc, asked, text, cursor, isFocused]);

  const isShown = isFocused && text !== '' && dismissed !== asked;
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
    else if (event.key === 'Tab' && !event.shiftKey && isCurrent) pick(Math.max(highlighted, 0));
    else if (event.key === 'Enter' && highlighted >= 0 && isCurrent) pick(highlighted);
    else return false;
    event.preventDefault();
    return true;
  };

  return { items, highlighted, pick, onKey };
}
