import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SearchDto } from '../bindings/SearchDto';
import type { SearchSuggestionDto } from '../bindings/SearchSuggestionDto';
import type { ViewKey } from '../bindings/ViewKey';
import { IpcContext } from '../ipc/context';
import { TYPING_PAUSE_MS } from '../state/useSearchField';
import { fakeIpc } from '../test/fakeIpc';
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
  save_items: [],
  ...over,
});

const field = () => screen.getByRole<HTMLInputElement>('combobox', { name: 'Search' });
const typeText = (value: string) => fireEvent.change(field(), { target: { value } });
const pause = () => act(() => vi.advanceTimersByTime(TYPING_PAUSE_MS));
const sentSearch = (query: string, more = {}) => ({ type: 'Search', query, scope: 'current', filter: null, ...more });

function draw(search: SearchDto | null, view: ViewKey, fake = fakeIpc()) {
  const send = vi.fn();
  const onRun = vi.fn();
  const bar = (next: SearchDto | null, at: ViewKey, focusRequest = 0) => (
    <IpcContext.Provider value={fake.ipc}>
      <SearchBar search={next} view={at} focusRequest={focusRequest} selectOnFocus send={send} onRun={onRun} />
    </IpcContext.Provider>
  );
  const { rerender } = render(bar(search, view));
  return { send, onRun, show: (next: SearchDto | null, at: ViewKey, focus = 0) => rerender(bar(next, at, focus)) };
}

describe('SearchBar', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('opens help at Search from the field and from the filters, as GNOME does', () => {
    const { send, show } = draw(null, inbox);
    expect(screen.getAllByRole('button', { name: 'Help' })).toHaveLength(1);
    show(found(), results);
    const buttons = screen.getAllByRole('button', { name: 'Help' });
    expect(buttons).toHaveLength(2);
    buttons.forEach((button) => fireEvent.click(button));
    expect(send.mock.calls).toEqual([
      [{ type: 'OpenHelp', topic: 'search' }],
      [{ type: 'OpenHelp', topic: 'search' }],
    ]);
  });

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

  it('a_search_view_opened_right_after_typing_shows_its_query', () => {
    const { send, show } = draw(null, inbox);
    typeText('pri');
    show(found({ query: 'is:starred', text_revision: 1 }), { kind: 'extension', id: '7' });
    expect(field().value).toBe('is:starred');
    pause();
    expect(send).not.toHaveBeenCalled();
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

/** An offer to replace the field with `query`. */
const offer = (label: string, query: string): SearchSuggestionDto => ({
  label: [
    { text: label.slice(0, 2), matched: true },
    { text: label.slice(2), matched: false },
  ],
  subtitle: `about ${label}`,
  kind: { type: 'operator' },
  query,
  cursor: query.length,
});
const offered = [offer('is:unread', 'is:unread '), offer('is:read', 'is:read ')];

const settle = () => act(async () => {});
const options = () => screen.queryAllByRole('option');
const press = (key: string) => fireEvent.keyDown(field(), { key });

/** The focused field after typing `is:`, with two offers under it. */
async function drawOffering() {
  const fake = fakeIpc();
  fake.ipc.searchSuggestions.mockImplementation(async (text: string) => (text === 'is:' ? offered : []));
  const drawn = draw(null, inbox, fake);
  act(() => field().focus());
  typeText('is:');
  await settle();
  return { ...drawn, ipc: fake.ipc };
}

describe('SearchBar suggestions', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('asks for the word at the cursor and lists what Rust offers', async () => {
    const { ipc } = await drawOffering();
    expect(ipc.searchSuggestions).toHaveBeenLastCalledWith('is:', 3);
    expect(options().map((option) => option.textContent)).toEqual([
      'is:unreadabout is:unread',
      'is:readabout is:read',
    ]);
    expect(field()).toHaveAttribute('aria-expanded', 'true');
  });

  it('picks the marked offer with Enter and searches for it', async () => {
    const { send } = await drawOffering();
    press('ArrowDown');
    press('ArrowDown');
    expect(options()[1]).toHaveAttribute('aria-selected', 'true');
    press('Enter');
    expect(field().value).toBe('is:read ');
    expect(field().selectionStart).toBe(8);
    pause();
    expect(send.mock.calls).toEqual([[sentSearch('is:read ')]]);
  });

  it('searches the typed text on Enter while nothing is marked', async () => {
    const { send } = await drawOffering();
    press('ArrowDown');
    press('ArrowUp');
    press('Enter');
    expect(field().value).toBe('is:');
    expect(send.mock.calls).toEqual([[sentSearch('is:')]]);
  });

  it('picks the first offer with Tab, and one by a click', async () => {
    await drawOffering();
    press('Tab');
    expect(field().value).toBe('is:unread ');

    typeText('is:');
    await settle();
    fireEvent.click(options()[1] as HTMLElement);
    expect(field().value).toBe('is:read ');
  });

  it('closes on Escape, and only the next one empties the field', async () => {
    await drawOffering();
    press('Escape');
    expect(options()).toEqual([]);
    expect(field().value).toBe('is:');
    press('Escape');
    expect(field().value).toBe('');
  });

  it('offers again for text typed anew after Escape', async () => {
    await drawOffering();
    press('Escape');
    typeText('is:x');
    await settle();
    typeText('is:');
    await settle();
    expect(options()).toHaveLength(2);
  });

  it('leaves the cursor alone after a pick that changed nothing', async () => {
    const fake = fakeIpc();
    fake.ipc.searchSuggestions.mockImplementation(async () => [offer('is:', 'is:')]);
    draw(null, inbox, fake);
    act(() => field().focus());
    typeText('is:');
    await settle();
    press('Tab');
    typeText('is: lunch');
    expect(field().selectionStart).toBe(9);
  });

  it('does not pick an offer made for older text', async () => {
    const { ipc } = await drawOffering();
    ipc.searchSuggestions.mockImplementation(() => new Promise(() => {}));
    typeText('is:r');
    press('Tab');
    fireEvent.click(options()[0] as HTMLElement);
    expect(field().value).toBe('is:r');
  });

  it('closes when the field loses the keyboard', async () => {
    await drawOffering();
    act(() => field().blur());
    expect(options()).toEqual([]);
  });

  it('search_save_menu_lists_and_runs_the_items', () => {
    const save = (action: string, label: string) => ({ action, label, enabled: true, checked: null, shortcut: null, submenu: null });
    const { onRun, show } = draw(found(), results);
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();

    show(found({ save_items: [save('ext:a:new', 'Save as new…'), save('ext:a:update', 'Update')] }), results);
    const button = screen.getByRole('button', { name: 'Save' });
    expect(button).toHaveAttribute('title', 'Save search');
    fireEvent.click(button);
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Save as new…', 'Update']);

    fireEvent.click(screen.getByRole('menuitem', { name: 'Update' }));
    expect(onRun).toHaveBeenCalledExactlyOnceWith('ext:a:update');
    expect(screen.queryByRole('menu')).toBeNull();
  });
});
