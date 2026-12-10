import { describe, expect, it } from 'vitest';

import type { ColumnDto } from '../bindings/ColumnDto';
import { standardScreen } from '../test/screenFixture';
import { dropPlace } from './dragColumns';
import { fitColumns, GUTTER } from './fitColumns';

const { columns } = standardScreen.snapshot.list;
const ids = (shown: ColumnDto[]) => shown.map((column) => column.id);

describe('fitColumns', () => {
  it('keeps every column and the gutter in a wide list', () => {
    const layout = fitColumns(columns, 1200);
    expect(ids(layout.columns)).toEqual(['unread', 'from', 'subject', 'attachments', 'star', 'size', 'date']);
    expect(layout.hasGutter).toBe(true);
    expect(layout.template).toBe(
      `${GUTTER}px 24px minmax(80px, 160px) minmax(120px, 1fr) 24px 24px minmax(96px, 96px) minmax(96px, 120px)`,
    );
  });

  it('drops the gutter, then size, then attachments as the list narrows', () => {
    // The minimums add up to 467 with the selection bar.
    expect(fitColumns(columns, 470)).toMatchObject({ hasGutter: false });
    expect(ids(fitColumns(columns, 470).columns)).toEqual(ids(columns));
    expect(ids(fitColumns(columns, 400).columns)).toEqual(['unread', 'from', 'subject', 'attachments', 'star', 'date']);
    expect(ids(fitColumns(columns, 360).columns)).toEqual(['unread', 'from', 'subject', 'star', 'date']);
  });

  it('never drops the subject, the sender or the date', () => {
    expect(ids(fitColumns(columns, 100).columns)).toEqual(['unread', 'from', 'subject', 'date']);
  });
});

describe('dropPlace', () => {
  const order = ['from', 'subject', 'size', 'date'];

  it('puts a column dragged rightwards after the one it is dropped on', () => {
    expect(dropPlace(order, 'from', 'subject')).toBe('size');
    expect(dropPlace(order, 'from', 'date')).toBeNull();
  });

  it('puts a column dragged leftwards before it', () => {
    expect(dropPlace(order, 'date', 'subject')).toBe('subject');
  });
});
