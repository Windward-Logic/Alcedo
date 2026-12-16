// The text of the search field. Rust holds the search; the field holds what is
// being typed, waits a moment before sending it, and takes Rust's text only
// when Rust rewrote it or the search was left.
import { useCallback, useEffect, useState } from 'react';

import type { FilterChange } from '../bindings/FilterChange';
import type { Intent } from '../bindings/Intent';
import type { SearchDto } from '../bindings/SearchDto';
import type { SearchScope } from '../bindings/SearchScope';
import type { ViewKey } from '../bindings/ViewKey';
import { viewId } from './screen';

/** GTK's search entry waits as long before it reports a change. */
export const TYPING_PAUSE_MS = 150;

export interface SearchField {
  text: string;
  /** The user typed: searched after a pause. */
  type(text: string): void;
  /** Search at once: Enter, a scope or filter button, a suggestion. */
  submit(change?: { text?: string; scope?: SearchScope; filter?: FilterChange }): void;
}

export function useSearchField(search: SearchDto | null, view: ViewKey, send: (intent: Intent) => void): SearchField {
  const [text, setText] = useState(search?.query ?? '');
  const [isPending, setPending] = useState(false);
  const here = viewId(view);
  const [seen, setSeen] = useState({ view: here, revision: search?.text_revision ?? 0 });
  const revision = search?.text_revision ?? seen.revision;

  // Adjusted while rendering, so the field never shows a stale text.
  if (seen.view !== here || seen.revision !== revision) {
    setSeen({ view: here, revision });
    // Opening a search-backed view brings its own query, which replaces what
    // was still waiting to be sent.
    const isOpened = seen.view !== here && view.kind === 'extension';
    const isRewritten = seen.revision !== revision && (!isPending || isOpened);
    // Typing after an emptied field must survive the way back arriving.
    const isLeft = seen.view !== here && here !== 'search' && !(isPending && seen.view === 'search');
    if (search && isRewritten) {
      setText(search.query);
      setPending(false);
    } else if (isLeft) {
      setText('');
      setPending(false);
    }
  }

  const scope = search?.scope ?? 'current';
  const submit = useCallback<SearchField['submit']>(
    (change = {}) => {
      const query = change.text ?? text;
      // Only real changes: React replays a same-value update queued here after
      // the adjustment above, which would undo the text Rust rewrote.
      if (query !== text) setText(query);
      if (isPending) setPending(false);
      send({ type: 'Search', query, scope: change.scope ?? scope, filter: change.filter ?? null });
    },
    [send, text, scope, isPending],
  );

  useEffect(() => {
    if (!isPending) return;
    const timer = window.setTimeout(() => submit(), TYPING_PAUSE_MS);
    return () => window.clearTimeout(timer);
  }, [isPending, submit]);

  const type = useCallback((typed: string) => {
    setText(typed);
    setPending(true);
  }, []);

  return { text, type, submit };
}
