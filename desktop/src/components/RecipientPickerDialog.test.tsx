import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { RecipientPickerItemDto } from '../bindings/RecipientPickerItemDto';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { PAGE_SIZE, RecipientPickerDialog } from './RecipientPickerDialog';

const person = (name: string, email: string): RecipientPickerItemDto => ({
  title: name,
  subtitle: email,
  kind: { type: 'person', text: `${name} <${email}>` },
});
const family: RecipientPickerItemDto = { title: 'Family', subtitle: '2 members', kind: { type: 'group', group: 3 } };
const book = [family, person('Alice', 'alice@x.org'), person('Carol', 'carol@x.org')];

function open() {
  const fake = fakeIpc();
  fake.ipc.recipientPicker.mockImplementation(async (tab, query, offset, limit) => {
    const shown = book.filter((item) => (tab === 'sent' ? false : item.title.toLowerCase().includes(query.toLowerCase())));
    return { items: shown.slice(offset, offset + limit), total: shown.length };
  });
  const answer = vi.fn();
  render(
    <IpcContext.Provider value={fake.ipc}>
      <RecipientPickerDialog field="To" onAnswer={answer} />
    </IpcContext.Provider>,
  );
  return { fake, answer };
}

const settle = () => act(async () => {});
const row = (name: RegExp) => within(screen.getByRole('listbox')).getByRole('option', { name });

describe('RecipientPickerDialog', () => {
  it('lists what Rust gives for the first tab and names itself after the field', async () => {
    const { fake } = open();
    await settle();
    expect(screen.getByRole('dialog', { name: 'Add to To' })).toBeInTheDocument();
    expect(fake.ipc.recipientPicker).toHaveBeenCalledWith('all', '', 0, PAGE_SIZE);
    expect(within(screen.getByRole('listbox')).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Family2 members',
      'Alicealice@x.org',
      'Carolcarol@x.org',
    ]);
  });

  it('asks again for another tab and for the search text', async () => {
    const { fake } = open();
    await settle();
    fireEvent.click(screen.getByRole('tab', { name: 'Sent' }));
    await settle();
    expect(fake.ipc.recipientPicker).toHaveBeenLastCalledWith('sent', '', 0, PAGE_SIZE);
    expect(screen.getByText('No addresses in Sent yet')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('tab', { name: 'All' }));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'car' } });
    await settle();
    expect(fake.ipc.recipientPicker).toHaveBeenLastCalledWith('all', 'car', 0, PAGE_SIZE);
    expect(within(screen.getByRole('listbox')).getAllByRole('option')).toHaveLength(1);
  });

  it('gives back the ticked rows, which stay ticked across a new search', async () => {
    const { answer } = open();
    await settle();
    expect(screen.getByRole('button', { name: 'Add' })).toBeDisabled();
    fireEvent.click(row(/Alice/));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'fam' } });
    await settle();
    fireEvent.click(row(/Family/));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: '' } });
    await settle();
    expect(row(/Alice/)).toHaveAttribute('aria-selected', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Add (2)' }));
    expect(answer).toHaveBeenCalledWith([person('Alice', 'alice@x.org'), family]);
  });

  it('unticks a row that is clicked twice', async () => {
    open();
    await settle();
    fireEvent.click(row(/Alice/));
    fireEvent.click(row(/Alice/));
    expect(screen.getByRole('button', { name: 'Add' })).toBeDisabled();
  });

  it('answers nothing on Cancel and on Escape', async () => {
    const { answer } = open();
    await settle();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(answer.mock.calls).toEqual([[null], [null]]);
  });

  it('fetches the next page when asked', async () => {
    const fake = fakeIpc();
    const many = Array.from({ length: PAGE_SIZE + 5 }, (_, n) => person(`P${n}`, `p${n}@x.org`));
    fake.ipc.recipientPicker.mockImplementation(async (_tab, _query, offset, limit) => ({
      items: many.slice(offset, offset + limit),
      total: many.length,
    }));
    render(
      <IpcContext.Provider value={fake.ipc}>
        <RecipientPickerDialog field="Cc" onAnswer={vi.fn()} />
      </IpcContext.Provider>,
    );
    await settle();
    expect(screen.getAllByRole('option')).toHaveLength(PAGE_SIZE);
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    await settle();
    expect(screen.getAllByRole('option')).toHaveLength(PAGE_SIZE + 5);
    expect(fake.ipc.recipientPicker).toHaveBeenLastCalledWith('all', '', PAGE_SIZE, PAGE_SIZE);
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull();
  });
});
