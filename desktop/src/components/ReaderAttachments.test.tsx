import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { AttachmentDto } from '../bindings/AttachmentDto';
import type { ReaderDto } from '../bindings/ReaderDto';
import { standardScreen } from '../test/screenFixture';
import { ReaderAttachments } from './ReaderAttachments';

const opened = standardScreen.snapshot.reader!;

function file(over: Partial<AttachmentDto> = {}): AttachmentDto {
  return {
    name: 'contract.pdf',
    mime: 'application/pdf',
    size_label: '193 B',
    sha256: 'a'.repeat(64),
    kind: 'pdf',
    details: 'PDF · 193 B',
    is_risky: false,
    is_ready: true,
    tooltip: 'contract.pdf (PDF · 193 B)\nClick to open, right-click to save',
    ...over,
  };
}

const brief = file({ name: 'brief.docx', sha256: 'b'.repeat(64), kind: 'document', details: 'DOCX · 22 B' });

function show(over: Partial<ReaderDto>) {
  const send = vi.fn();
  const reader: ReaderDto = {
    ...opened,
    attachments: [],
    attachments_pending: false,
    save_all: { state: 'hidden' },
    ...over,
  };
  render(<ReaderAttachments reader={reader} send={send} />);
  return { send, reader };
}

const ready = { state: 'ready', tooltip: 'Save all 2 attachments to a folder' } as const;

describe('ReaderAttachments', () => {
  it('draws nothing when there is nothing attached or pending', () => {
    show({});
    expect(screen.queryByRole('list')).toBeNull();
  });

  it('shows each chip as a button with its name, details and tooltip', () => {
    show({ attachments: [file()] });
    const chip = screen.getByRole('button', { name: /contract\.pdf/ });
    expect(chip).toHaveTextContent('PDF · 193 B');
    expect(chip).toHaveAttribute('title', 'contract.pdf (PDF · 193 B)\nClick to open, right-click to save');
    expect(chip).toBeEnabled();
  });

  it('a click sends Open for that file of the open message', async () => {
    const { send, reader } = show({ attachments: [file(), brief] });
    await userEvent.click(screen.getByRole('button', { name: /brief\.docx/ }));
    expect(send).toHaveBeenCalledWith({
      type: 'Attachment',
      action: { kind: 'open', message: reader.id, sha256: brief.sha256 },
    });
  });

  it('a chip whose bytes are not here does nothing and has no tooltip', async () => {
    const { send } = show({ attachments: [file({ is_ready: false, tooltip: null })] });
    const chip = screen.getByRole('button', { name: /contract\.pdf/ });
    expect(chip).toBeDisabled();
    expect(chip).not.toHaveAttribute('title');
    await userEvent.click(chip);
    expect(send).not.toHaveBeenCalled();
  });

  it('a risky chip shows the warning tile and Rust’s tooltip, and still sends Open', async () => {
    const tooltip = 'May be unsafe — click to enable, then open or save';
    const { send } = show({ attachments: [file({ is_risky: true, tooltip })] });
    const chip = screen.getByRole('button', { name: /contract\.pdf/ });
    expect(chip).toHaveClass('is-risky');
    expect(chip).toHaveAttribute('title', tooltip);
    expect(chip.querySelector('.tint-warning')).not.toBeNull();
    await userEvent.click(chip);
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ action: expect.objectContaining({ kind: 'open' }) }));
  });

  it('tints the tile by file type', () => {
    show({ attachments: [file(), brief] });
    expect(screen.getByRole('button', { name: /contract\.pdf/ }).querySelector('.tint-red')).not.toBeNull();
    expect(screen.getByRole('button', { name: /brief\.docx/ }).querySelector('.tint-blue')).not.toBeNull();
  });

  it('shows the pending chip as a disabled "Attachment …"', () => {
    show({ attachments_pending: true });
    const chip = screen.getByRole('button', { name: /Attachment/ });
    expect(chip).toBeDisabled();
    expect(chip).toHaveTextContent('…');
    expect(chip).toHaveAttribute('title', 'Attachments are still loading');
  });

  it('shows Save all with Rust’s tooltip and sends Save All for the message', async () => {
    const { send, reader } = show({ attachments: [file(), brief], save_all: ready });
    const button = screen.getByRole('button', { name: 'Save all' });
    expect(button).toHaveAttribute('title', ready.tooltip);
    await userEvent.click(button);
    expect(send).toHaveBeenCalledWith({ type: 'Attachment', action: { kind: 'save_all', message: reader.id } });
  });

  it('greys Save all out while the files load, and hides it when Rust says hidden', () => {
    const { unmount } = render(
      <ReaderAttachments
        reader={{
          ...opened,
          attachments: [file(), brief],
          save_all: { state: 'loading', tooltip: 'Attachments are still loading' },
        }}
        send={vi.fn()}
      />,
    );
    expect(screen.getByRole('button', { name: 'Save all' })).toBeDisabled();
    unmount();
    render(
      <ReaderAttachments reader={{ ...opened, attachments: [file()], save_all: { state: 'hidden' } }} send={vi.fn()} />,
    );
    expect(screen.queryByRole('button', { name: 'Save all' })).toBeNull();
  });

  it('the menu key opens Open / Save to File… / Save All… and Save sends Save for that file', async () => {
    const { send, reader } = show({ attachments: [file(), brief], save_all: ready });
    screen.getByRole('button', { name: /brief\.docx/ }).focus();
    await userEvent.keyboard('{ContextMenu}');
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual([
      'Open',
      'Save to File…',
      'Save All…',
    ]);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Save to File…' }));
    expect(send).toHaveBeenCalledWith({
      type: 'Attachment',
      action: { kind: 'save', message: reader.id, sha256: brief.sha256 },
    });
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('Shift+F10 opens the same menu, and Save All… sends Save All', async () => {
    const { send, reader } = show({ attachments: [file(), brief], save_all: ready });
    screen.getByRole('button', { name: /contract\.pdf/ }).focus();
    await userEvent.keyboard('{Shift>}{F10}{/Shift}');
    await userEvent.click(screen.getByRole('menuitem', { name: 'Save All…' }));
    expect(send).toHaveBeenCalledWith({ type: 'Attachment', action: { kind: 'save_all', message: reader.id } });
  });

  it('a right-click opens the menu instead of opening the file', async () => {
    const { send } = show({ attachments: [file()] });
    await userEvent.pointer({ keys: '[MouseRight]', target: screen.getByRole('button', { name: /contract\.pdf/ }) });
    expect(screen.getByRole('menu')).toBeInTheDocument();
    expect(send).not.toHaveBeenCalled();
  });

  it('leaves Save All… out of the menu for a single file, and Escape closes the menu', async () => {
    const { send } = show({ attachments: [file()] });
    screen.getByRole('button', { name: /contract\.pdf/ }).focus();
    await userEvent.keyboard('{ContextMenu}');
    expect(screen.queryByRole('menuitem', { name: 'Save All…' })).toBeNull();
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  it('shows the Save All… item greyed out while loading', async () => {
    show({ attachments: [file(), brief], save_all: { state: 'loading', tooltip: 'Attachments are still loading' } });
    screen.getByRole('button', { name: /contract\.pdf/ }).focus();
    await userEvent.keyboard('{ContextMenu}');
    expect(screen.getByRole('menuitem', { name: 'Save All…' })).toBeDisabled();
  });

  it('sends nothing when the page has no way to send', async () => {
    render(<ReaderAttachments reader={{ ...opened, attachments: [file()] }} />);
    expect(screen.getByRole('button', { name: /contract\.pdf/ })).toBeDisabled();
  });
});
