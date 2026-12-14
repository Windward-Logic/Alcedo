import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { InviteBannerDto } from '../bindings/InviteBannerDto';
import type { SourceViewerDto } from '../bindings/SourceViewerDto';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { InviteBanner } from './InviteBanner';
import { ReaderOptionsMenu } from './ReaderOptionsMenu';
import { SourceViewerDialog } from './SourceViewerDialog';

const MESSAGE = 9;
const msg = (action: object) => ({ type: 'Message', id: MESSAGE, action });

const invite = (overrides: Partial<InviteBannerDto> = {}): InviteBannerDto => ({
  title: 'Team standup',
  when: 'Thu, Dec 17, 10:00 – 11:00 · EST',
  location: 'Conference Room B',
  is_cancelled: false,
  buttons: [
    { status: 'accepted', label: 'Accept', tooltip: 'Reply that you will attend', is_current: false },
    { status: 'tentative', label: 'Tentative', tooltip: 'Maybe', is_current: false },
    { status: 'declined', label: 'Decline', tooltip: 'No', is_current: false },
  ],
  is_busy: false,
  answered: null,
  add_to_calendar: null,
  ...overrides,
});

describe('InviteBanner', () => {
  it('shows the words Rust made and sends the chosen reply for its message', async () => {
    const send = vi.fn();
    render(<InviteBanner invite={invite()} message={MESSAGE} send={send} />);
    expect(screen.getByText('Thu, Dec 17, 10:00 – 11:00 · EST')).toBeInTheDocument();
    expect(screen.getByText('Conference Room B')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Tentative' }));
    expect(send).toHaveBeenCalledWith(msg({ kind: 'invite_reply', status: 'tentative' }));
  });

  it('draws invite text as text, never as markup', () => {
    const { container } = render(
      <InviteBanner invite={invite({ title: '<img src=x onerror=alert(1)>', location: '<b>room</b>' })} message={MESSAGE} send={vi.fn()} />,
    );
    expect(container.querySelector('img, b')).toBeNull();
    expect(screen.getByText('<b>room</b>')).toBeInTheDocument();
  });

  it('waits while a reply is being sent', () => {
    render(<InviteBanner invite={invite({ is_busy: true })} message={MESSAGE} send={vi.fn()} />);
    for (const name of ['Accept', 'Tentative', 'Decline']) expect(screen.getByRole('button', { name })).toBeDisabled();
  });

  it('replaces the buttons with the answered line and Change', async () => {
    const send = vi.fn();
    const answered = { text: 'You accepted · reply sent', change_label: 'Change', change_tooltip: 'Send a different response' };
    render(<InviteBanner invite={invite({ buttons: [], answered })} message={MESSAGE} send={send} />);
    expect(screen.getByText('You accepted · reply sent')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Accept' })).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'Change' }));
    expect(send).toHaveBeenCalledWith(msg({ kind: 'change_invite_reply' }));
  });

  it('offers Add to Calendar off, with the reason, while the file is not readable', () => {
    const add = { label: 'Add to Calendar', tooltip: 'Loading calendar file…', is_enabled: false };
    render(<InviteBanner invite={invite({ buttons: [], add_to_calendar: add })} message={MESSAGE} send={vi.fn()} />);
    const button = screen.getByRole('button', { name: 'Add to Calendar' });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('title', 'Loading calendar file…');
  });
});

describe('ReaderOptionsMenu', () => {
  const options = [
    { label: 'View Source', is_enabled: true, action: { kind: 'view_source' } as const },
    { label: 'Save to File…', is_enabled: true, action: { kind: 'save_source' } as const },
  ];

  it('lists what Rust offers and sends the chosen action', async () => {
    const send = vi.fn();
    render(<ReaderOptionsMenu options={options} message={MESSAGE} send={send} />);
    await userEvent.click(screen.getByRole('button', { name: 'Message Options' }));
    await userEvent.click(screen.getByRole('menuitem', { name: 'View Source' }));
    expect(send).toHaveBeenCalledWith(msg({ kind: 'view_source' }));
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('shows nothing when there are no options', () => {
    const { container } = render(<ReaderOptionsMenu options={[]} message={MESSAGE} send={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe('SourceViewerDialog', () => {
  const viewer = (overrides: Partial<SourceViewerDto> = {}): SourceViewerDto => ({
    message: MESSAGE,
    title: 'Message Source',
    close_label: 'Close',
    save_label: 'Save to File…',
    frame_url: 'http://alcedo-mail.localhost/raw/9?k=abc',
    can_save: true,
    ...overrides,
  });
  const show = (dto: SourceViewerDto) => {
    const fake = fakeIpc();
    render(
      <IpcContext.Provider value={fake.ipc}>
        <SourceViewerDialog viewer={dto} />
      </IpcContext.Provider>,
    );
    return fake;
  };

  it('frames the raw address with every sandbox right off, and parses nothing itself', () => {
    show(viewer());
    const frame = document.querySelector('iframe');
    expect(frame?.getAttribute('sandbox')).toBe('');
    expect(frame?.getAttribute('src')).toBe('http://alcedo-mail.localhost/raw/9?k=abc');
    expect(frame?.hasAttribute('srcdoc')).toBe(false);
  });

  it('has no frame while the source loads', () => {
    show(viewer({ frame_url: null }));
    expect(document.querySelector('iframe')).toBeNull();
  });

  it('closes and saves through Rust, by message', async () => {
    const fake = show(viewer());
    await userEvent.click(screen.getByRole('button', { name: 'Save to File…' }));
    await userEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(fake.ipc.intent).toHaveBeenNthCalledWith(1, msg({ kind: 'save_source' }));
    expect(fake.ipc.intent).toHaveBeenNthCalledWith(2, msg({ kind: 'close_source' }));
  });

  it('closes on Escape', async () => {
    const fake = show(viewer());
    await userEvent.keyboard('{Escape}');
    expect(fake.ipc.intent).toHaveBeenCalledWith(msg({ kind: 'close_source' }));
  });
});
