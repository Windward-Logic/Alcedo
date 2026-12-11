import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SearchDto } from '../bindings/SearchDto';
import type { ViewKey } from '../bindings/ViewKey';
import { TYPING_PAUSE_MS } from '../state/useSearchField';
import { SearchBar } from './SearchBar';

const inbox: ViewKey = { kind: 'folder', id: 1 };
const results: ViewKey = { kind: 'search' };
const found = (over: Partial<SearchDto> = {}): SearchDto => ({
  query: 'from:sam',
  text_revision: 0,
  scope: 'current',
  here_label: 'Inbox',
  folder_in_query: false,
  unread: false,
  starred: false,
  attachment: false,
  ...over,
});

const field = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'Search' });
const typeText = (value: string) => fireEvent.change(field(), { target: { value } });
const pause = () => act(() => vi.advanceTimersByTime(TYPING_PAUSE_MS));
const sentSearch = (query: string, more = {}) => ({ type: 'Search', query, scope: 'current', filter: null, ...more });

function draw(search: SearchDto | null, view: ViewKey) {
  const send = vi.fn();
  const bar = (next: SearchDto | null, at: ViewKey, focusRequest = 0) => (
    <SearchBar search={next} view={at} focusRequest={focusRequest} send={send} />
  );
  const { rerender } = render(bar(search, view));
  return { send, show: (next: SearchDto | null, at: ViewKey, focus = 0) => rerender(bar(next, at, focus)) };
}

describe('SearchBar', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('searches once, after the typing pauses', () => {
    const { send } = draw(null, inbox);
    typeText('fro');
    act(() => vi.advanceTimersByTime(TYPING_PAUSE_MS - 1));
    typeText('from:sam');
    expect(send).not.toHaveBeenCalled();
    pause();
    expect(send.mock.calls).toEqual([[sentSearch('from:sam')]]);
  });

  it('searches at once on Enter, and only once', () => {
    const { send } = draw(null, inbox);
    typeText('from:sam');
    fireEvent.keyDown(field(), { key: 'Enter' });
    pause();
    expect(send.mock.calls).toEqual([[sentSearch('from:sam')]]);
  });

  it('empties the field and searches for nothing on Escape', () => {
    const { send } = draw(found(), results);
    fireEvent.keyDown(field(), { key: 'Escape' });
    expect(field().value).toBe('');
    expect(send).toHaveBeenCalledWith(sentSearch(''));
  });

  it('keeps what is being typed when an older result arrives', () => {
    const { show } = draw(null, inbox);
    typeText('from:sam ');
    pause();
    typeText('from:sam lunch');
    show(found(), results);
    expect(field().value).toBe('from:sam lunch');
  });

  it('takes the query Rust rewrote for a filter button', () => {
    const { send, show } = draw(found(), results);
    fireEvent.click(screen.getByRole('button', { name: 'Unread' }));
    expect(send).toHaveBeenCalledWith(sentSearch('from:sam', { filter: { filter: 'unread', on: true } }));
    show(found({ query: 'from:sam is:unread', text_revision: 1, unread: true }), results);
    expect(field().value).toBe('from:sam is:unread');
    expect(screen.getByRole('button', { name: 'Unread' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('is emptied when the search is left for a folder', () => {
    const { show } = draw(found(), results);
    expect(field().value).toBe('from:sam');
    show(null, inbox);
    expect(field().value).toBe('');
    expect(screen.queryByRole('toolbar')).toBeNull();
  });

  it('keeps new typing when an emptied field brings the folder back', () => {
    const { show, send } = draw(found(), results);
    typeText('');
    pause();
    typeText('pri');
    show(null, inbox);
    expect(field().value).toBe('pri');
    pause();
    expect(send).toHaveBeenLastCalledWith(sentSearch('pri'));
  });

  it('locks the scope while the query names a folder', () => {
    draw(found({ folder_in_query: true }), results);
    expect(screen.getByRole('button', { name: 'Inbox' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'All mail' })).toBeDisabled();
  });

  it('takes the keyboard when Rust asks', () => {
    const { show } = draw(null, inbox);
    expect(field()).not.toHaveFocus();
    show(null, inbox, 1);
    expect(field()).toHaveFocus();
  });
});
