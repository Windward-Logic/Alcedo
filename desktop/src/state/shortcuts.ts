// Runs the actions of Rust's table from the keyboard. No key is written here:
// every binding comes from the snapshot's `actions`.
import { useEffect } from 'react';

import type { ActionDto } from '../bindings/ActionDto';
import type { ActionScope } from '../bindings/ActionScope';
import type { KeyDto } from '../bindings/KeyDto';
import type { KeyPressDto } from '../bindings/KeyPressDto';

/** Marks the part of the page where list-scoped keys work. */
export const LIST_SCOPE_ATTRIBUTE = 'data-shortcut-list';

/** Marks the fields where palette-scoped keys work while typing. */
export const SEARCH_SCOPE_ATTRIBUTE = 'data-shortcut-search';

/** A key press as the browser reported it, for Rust to read (the Keyboard
 * tab's "Set shortcut"). Nothing is decided here. */
export function keyPressOf(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'metaKey'>): KeyPressDto {
  return { key: event.key, ctrl: event.ctrlKey, shift: event.shiftKey, alt: event.altKey, meta: event.metaKey };
}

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

/** Whether keys of `scope` work while `target` has the keyboard. A list key
 * needs the keyboard in the list, or nowhere in particular. */
function worksFrom(scope: ActionScope, target: Element): boolean {
  if (isTypingTarget(target)) {
    return scope === 'app' || (scope === 'palette' && target.closest(`[${SEARCH_SCOPE_ATTRIBUTE}]`) !== null);
  }
  if (scope !== 'list') return true;
  return target === document.body || target.closest(`[${LIST_SCOPE_ATTRIBUTE}]`) !== null;
}

/** The action `event` asks for, if any. */
export function actionFor(actions: ActionDto[], event: KeyboardEvent): ActionDto | undefined {
  const target = event.target instanceof Element ? event.target : document.body;
  return actions.find(
    (action) => worksFrom(action.scope, target) && action.keys.some((chord) => matches(chord, event)),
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
