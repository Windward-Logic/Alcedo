import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { ReaderDto } from '../bindings/ReaderDto';
import { ExtensionReaderBars } from '../extension/ExtensionReaderBars';
import { extensionRegistry } from '../extension/registry';
import type { ReaderBarProps } from '../extension/types';
import { standardScreen } from '../test/screenFixture';
import { MAIL_FRAME_SANDBOX, Reader } from './Reader';

const opened = standardScreen.snapshot.reader!;

function renderReader(reader: ReaderDto | null) {
  const props = { reader, onLoadRemoteImages: vi.fn(), onAlwaysLoadFrom: vi.fn() };
  render(<Reader {...props} />);
  return props;
}

describe('Reader', () => {
  it('shows the remote-image banner only while images are blocked', () => {
    const { unmount } = render(
      <Reader reader={{ ...opened, has_blocked_remote_images: false }} onLoadRemoteImages={vi.fn()} onAlwaysLoadFrom={vi.fn()} />,
    );
    expect(screen.queryByRole('button', { name: 'Load remote images' })).toBeNull();
    unmount();
    renderReader({ ...opened, has_blocked_remote_images: true });
    expect(screen.getByRole('button', { name: 'Load remote images' })).toBeInTheDocument();
  });

  it('banner buttons load images for this mail or always for its sender', async () => {
    const props = renderReader({ ...opened, has_blocked_remote_images: true });
    await userEvent.click(screen.getByRole('button', { name: 'Load remote images' }));
    expect(props.onLoadRemoteImages).toHaveBeenCalledWith(opened.id);
    await userEvent.click(screen.getByRole('button', { name: 'Always from this sender' }));
    expect(props.onAlwaysLoadFrom).toHaveBeenCalledWith(opened.from.map((a) => a.email));
  });

  it('puts the mail in a frame with exactly the allowed sandbox flags', () => {
    renderReader(opened);
    const frame = screen.getByTitle('Message body');
    expect(frame.getAttribute('sandbox')).toBe(MAIL_FRAME_SANDBOX);
    expect(MAIL_FRAME_SANDBOX).toBe('allow-popups allow-popups-to-escape-sandbox');
    expect(frame).toHaveAttribute('referrerpolicy', 'no-referrer');
    expect(frame).toHaveAttribute('src', opened.doc_url);
  });

  it('says how many messages are selected instead of showing one', () => {
    const { placeholder } = standardScreen.multi_select.snapshot.list.selection;
    render(<Reader reader={null} placeholder={placeholder} onLoadRemoteImages={vi.fn()} onAlwaysLoadFrom={vi.fn()} />);
    expect(screen.getByText('3 messages selected')).toBeInTheDocument();
    expect(screen.queryByText('No message selected')).toBeNull();
  });

  it('shows loading text until the body is ready', () => {
    renderReader({ ...opened, doc_url: null });
    expect(screen.queryByTitle('Message body')).toBeNull();
    expect(screen.getByText('Loading…')).toBeInTheDocument();
  });

  it('closes a chip menu when another message is shown', async () => {
    const file = {
      name: 'a.pdf', mime: 'application/pdf', size_label: '1 KB', sha256: 'c'.repeat(64), kind: 'pdf' as const,
      details: 'PDF · 1 KB', is_risky: false, is_ready: true, tooltip: null,
    };
    const first = { ...opened, attachments: [file] };
    const send = vi.fn();
    const { rerender } = render(<Reader reader={first} onLoadRemoteImages={vi.fn()} onAlwaysLoadFrom={vi.fn()} send={send} />);
    screen.getByRole('button', { name: /a\.pdf/ }).focus();
    await userEvent.keyboard('{ContextMenu}');
    expect(screen.getByRole('menu')).toBeInTheDocument();
    rerender(<Reader reader={{ ...first, id: first.id + 1 }} onLoadRemoteImages={vi.fn()} onAlwaysLoadFrom={vi.fn()} send={send} />);
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('reader_bar_gets_only_the_message_id', () => {
    const drawn: ReaderBarProps[] = [];
    const Bar = (props: ReaderBarProps) => {
      drawn.push(props);
      return <p>bar for {props.messageId ?? 'none'}</p>;
    };
    extensionRegistry.install([{ name: 'a', readerBars: Bar }], () => {});
    try {
      const show = (reader: ReaderDto | null) => (
        <Reader
          reader={reader}
          bars={<ExtensionReaderBars messageId={reader?.id ?? null} />}
          onLoadRemoteImages={vi.fn()}
          onAlwaysLoadFrom={vi.fn()}
        />
      );
      const { rerender } = render(show(opened));
      const bar = screen.getByText(`bar for ${opened.id}`);
      expect(Object.keys(drawn.at(-1)!).sort()).toEqual(['host', 'messageId']);

      // The same element, not a new one: a bar that remounted would lose what it was told.
      rerender(show(null));
      expect(screen.getByText('bar for none')).toBe(bar);
    } finally {
      extensionRegistry.install([], () => {});
    }
  });
});
