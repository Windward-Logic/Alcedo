import { useEffect, useState } from 'react';

import type { ListMeta } from '../bindings/ListMeta';
import type { RowDto } from '../bindings/RowDto';
import type { Ipc } from '../ipc/types';
import { viewId } from './screen';

/** Rows fetched beyond each edge of the visible ones. */
export const FETCH_MARGIN = 50;

/** Rows kept beyond each edge; farther ones are dropped so memory stays flat
 * however far the list is scrolled. */
const KEEP_MARGIN = 300;

interface Cache {
  view: string;
  version: number;
  rows: Map<number, RowDto>;
}

const EMPTY: Map<number, RowDto> = new Map();

/** Rows `first..=last` (plus a margin) of the list on screen, by index. Rows
 * of an older list version stay visible until the new ones arrive. */
export function useListRows(ipc: Ipc, list: ListMeta, first: number, last: number): Map<number, RowDto> {
  const [cache, setCache] = useState<Cache>({ view: '', version: -1, rows: EMPTY });
  const view = viewId(list.view);
  const start = Math.max(0, first - FETCH_MARGIN);
  const end = Math.min(list.total, last + 1 + FETCH_MARGIN);
  const listView = list.view;

  useEffect(() => {
    if (end <= start) return;
    const current = cache.view === view && cache.version === list.version;
    if (current && covers(cache.rows, start, end)) return;
    let cancelled = false;
    ipc
      .listWindow(listView, start, end - start)
      .then((window) => {
        if (cancelled || viewId(window.view) !== view || window.version !== list.version) return;
        setCache((previous) => {
          const keepFrom = start - KEEP_MARGIN;
          const keepTo = end + KEEP_MARGIN;
          const rows = new Map<number, RowDto>();
          if (previous.view === view && previous.version === window.version) {
            for (const [index, row] of previous.rows) {
              if (index >= keepFrom && index < keepTo) rows.set(index, row);
            }
          }
          window.rows.forEach((row, offset) => rows.set(window.start + offset, row));
          return { view, version: window.version, rows };
        });
      })
      .catch((error: unknown) => console.debug('list window failed', error));
    return () => {
      cancelled = true;
    };
  }, [ipc, view, listView, list.version, start, end, cache]);

  return cache.view === view ? cache.rows : EMPTY;
}

function covers(rows: Map<number, RowDto>, start: number, end: number): boolean {
  for (let index = start; index < end; index++) {
    if (!rows.has(index)) return false;
  }
  return true;
}
