// Runs the actions of Rust's table from the keyboard. No key is written here:
// every binding comes from the snapshot's `actions`.
import { useEffect } from 'react';

import type { ActionDto } from '../bindings/ActionDto';
import type { KeyDto } from '../bindings/KeyDto';

/** Marks the part of the page where list-scoped keys work. */
export const LIST_SCOPE_ATTRIBUTE = 'data-shortcut-list';

/** A letter's case does not matter, and Shift does not matter for a symbol
 * that needs it on some keyboards (`#`, `?`). */
export function matches(chord: KeyDto, event: KeyboardEvent): boolean {
  const isSymbol = chord.key.length === 1 && chord.key.toLowerCase() === chord.key.toUpperCase();
  return (
    event.key.toLowerCase() === chord.key.toLowerCase() &&
    event.ctrlKey === chord.ctrl &&
    event.altKey === chord.alt &&
    (isSymbol || event.shiftKey === chord.shift) &&
    !event.metaKey
  );
}

function isTypingTarget(target: Element): boolean {
  return target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])') !== null;
}

/** The action `event` asks for, if any. List actions need the keyboard to be
 * in the list, or nowhere in particular. */
export function actionFor(actions: ActionDto[], event: KeyboardEvent): ActionDto | undefined {
  const target = event.target instanceof Element ? event.target : document.body;
  if (isTypingTarget(target)) return undefined;
  const inList = target === document.body || target.closest(`[${LIST_SCOPE_ATTRIBUTE}]`) !== null;
  return actions.find(
    (action) => (action.scope === 'window' || inList) && action.keys.some((chord) => matches(chord, event)),
  );
}

/** Call `run` with the id of the action each key press asks for. */
export function useShortcuts(actions: ActionDto[], run: (id: string) => void): void {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const action = actionFor(actions, event);
      if (!action) return;
      event.preventDefault();
      run(action.id);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [actions, run]);
}
