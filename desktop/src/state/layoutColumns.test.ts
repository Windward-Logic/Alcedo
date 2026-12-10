import { describe, expect, it } from 'vitest';

import type { ColumnDto } from '../bindings/ColumnDto';
import { standardScreen } from '../test/screenFixture';
import { dropPlace } from './dragColumns';
import { BUTTON_SLOT, GUTTER, layoutColumns } from './layoutColumns';

const { columns } = standardScreen.snapshot.list;
const ids = (shown: ColumnDto[]) => shown.map((column) => column.id);
const ALL = ['unread', 'from', 'subject', 'attachments', 'star', 'size', 'date'];
/** The selection bar, the button slot and every column at its set width, the
 * subject at its minimum. */
const NEEDED = 3 + BUTTON_SLOT + 24 + 160 + 120 + 24 + 24 + 96 + 120;

describe('layoutColumns', () => {
  it('gives the subject the room left over and the others their set widths', () => {
    const layout = layoutColumns(columns, 1200);
    expect(layout.hasGutter).toBe(true);
    expect(layout.template).toBe(`${GUTTER}px 24px 160px minmax(120px, 1fr) 24px 24px 96px 120px`);
  });

  it('keeps a width the user set, however narrow the list is', () => {
    const widened = columns.map((column) => (column.id === 'from' ? { ...column, width: 300 } : column));
    expect(layoutColumns(widened, 360).template).toContain('300px minmax(120px, 1fr)');
  });

  it.each([1200, 900, 600, 360, 100])('hides no column in a %i px list', (available) => {
    expect(ids(layoutColumns(columns, available).columns)).toEqual(ALL);
  });

  it('scrolls sideways once the set widths and the least subject do not fit', () => {
    expect(layoutColumns(columns, 360)).toMatchObject({ minWidth: NEEDED, hasGutter: false });
  });

  it('gives up the empty gutter before it scrolls', () => {
    expect(layoutColumns(columns, NEEDED + GUTTER)).toMatchObject({ hasGutter: true, minWidth: NEEDED + GUTTER });
    expect(layoutColumns(columns, NEEDED + GUTTER - 1)).toMatchObject({ hasGutter: false, minWidth: NEEDED });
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
