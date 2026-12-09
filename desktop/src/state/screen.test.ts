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
    expect(applyPatch(screen, { seq: screen.seq + 2, kind: { type: 'Error', message: 'x' } }).kind).toBe('gap');
    expect(applyPatch(screen, { seq: screen.seq, kind: { type: 'Error', message: 'x' } }).kind).toBe('stale');
  });
});
