import { describe, expect, it } from 'vitest';

import { standardScreen } from '../test/screenFixture';
import { applyPatch, fromSnapshot } from './screen';

const screen = fromSnapshot(standardScreen.snapshot);

describe('applyPatch', () => {
  it('replaces the open message', () => {
    const result = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'Reader', reader: null } });
    expect(result.kind).toBe('applied');
    if (result.kind === 'applied') expect(result.screen.reader).toBeNull();
  });

  it('follows the list to its new view', () => {
    const list = { ...screen.list, view: { kind: 'folder' as const, id: 7 } };
    const result = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'ListChanged', list } });
    if (result.kind !== 'applied') throw new Error(result.kind);
    expect(result.screen.view).toEqual({ kind: 'folder', id: 7 });
  });

  it('keeps folder trees in account order when one is replaced', () => {
    const [first] = screen.folderTrees;
    const result = applyPatch(screen, {
      seq: screen.seq + 1,
      kind: { type: 'FolderTree', tree: { ...first!, collapsed: true } },
    });
    if (result.kind !== 'applied') throw new Error(result.kind);
    expect(result.screen.folderTrees.map((t) => t.account)).toEqual(screen.folderTrees.map((t) => t.account));
    expect(result.screen.folderTrees[0]!.collapsed).toBe(true);
  });

  it('reports a gap and a stale patch', () => {
    expect(applyPatch(screen, { seq: screen.seq + 2, kind: { type: 'Toasts', toasts: [] } }).kind).toBe('gap');
    expect(applyPatch(screen, { seq: screen.seq, kind: { type: 'Toasts', toasts: [] } }).kind).toBe('stale');
  });
});

describe('applyPatch: toasts and the question', () => {
  it('replaces the toasts and shows then drops the question', () => {
    const toast = { id: 1, text: 'Moved to Trash.', undo: true, undo_label: 'Undo', timeout_ms: 8000 };
    const confirm = { id: 2, title: 't', body: 'b', accept_label: 'a', cancel_label: 'c', other_label: null, date: null, detail: null, is_destructive: true };
    const toasted = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'Toasts', toasts: [toast] } });
    if (toasted.kind !== 'applied') throw new Error(toasted.kind);
    const asked = applyPatch(toasted.screen, { seq: screen.seq + 2, kind: { type: 'Confirm', confirm } });
    if (asked.kind !== 'applied') throw new Error(asked.kind);
    expect([asked.screen.toasts, asked.screen.confirm]).toEqual([[toast], confirm]);
    const answered = applyPatch(asked.screen, { seq: screen.seq + 3, kind: { type: 'Confirm', confirm: null } });
    if (answered.kind !== 'applied') throw new Error(answered.kind);
    expect(answered.screen.confirm).toBeNull();
  });
});
