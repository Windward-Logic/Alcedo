import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { ReactionsDto } from '../bindings/ReactionsDto';
import type { UnsubscribeDto } from '../bindings/UnsubscribeDto';
import { COPIED_MS, OtpBanner } from './OtpBanner';
import { ReactionStrip } from './ReactionStrip';
import { UnsubscribeButton } from './UnsubscribeButton';

const MESSAGE = 7;

describe('UnsubscribeButton', () => {
  const dto = (state: UnsubscribeDto['state'], label = 'Unsubscribe'): UnsubscribeDto => ({ state, label });

  it('shows nothing when the message offers no way out', () => {
    const { container } = render(<UnsubscribeButton unsubscribe={dto('unavailable')} message={MESSAGE} send={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('asks Rust, which asks the question; it does not send anything itself', async () => {
    const send = vi.fn();
    render(<UnsubscribeButton unsubscribe={dto('available')} message={MESSAGE} send={send} />);
    await userEvent.click(screen.getByRole('button', { name: 'Unsubscribe' }));
    expect(send).toHaveBeenCalledWith({ type: 'Message', id: MESSAGE, action: { kind: 'unsubscribe' } });
  });

  it.each(['running', 'done'] as const)('is off while it is %s', (state) => {
    render(<UnsubscribeButton unsubscribe={dto(state, state === 'done' ? 'Unsubscribed' : 'Unsubscribe')} message={MESSAGE} send={vi.fn()} />);
    expect(screen.getByRole('button')).toBeDisabled();
  });
});

describe('OtpBanner', () => {
  afterEach(() => vi.useRealTimers());
  const code = { text: '482 913', copy_label: 'Copy' };

  it('shows the code Rust formatted and copies once, then says Copied for a moment', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const send = vi.fn();
    render(<OtpBanner code={code} message={MESSAGE} send={send} />);
    expect(screen.getByText('482 913')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Copy' }));
    expect(send).toHaveBeenCalledWith({ type: 'Message', id: MESSAGE, action: { kind: 'copy_code' } });
    expect(screen.getByRole('button', { name: 'Copied' })).toBeDisabled();
    // A second click on the code while it says Copied copies nothing more.
    await userEvent.click(screen.getByText('482 913'));
    expect(send).toHaveBeenCalledTimes(1);
    act(() => void vi.advanceTimersByTime(COPIED_MS + 10));
    expect(screen.getByRole('button', { name: 'Copy' })).toBeEnabled();
  });
});

describe('ReactionStrip', () => {
  const quick = ['👍', '❤️', '😂', '🎉', '😮', '😢'];
  const reactions = (overrides: Partial<ReactionsDto> = {}): ReactionsDto => ({
    chips: [
      { emoji: '👍', count: 2, tooltip: 'Priya\nSam', is_mine: false },
      { emoji: '🎉', count: 1, tooltip: 'You', is_mine: true },
    ],
    button: { label: 'Add reaction', is_enabled: true, tooltip: 'Add reaction', emoji: quick, more_label: 'More reactions…' },
    line: null,
    original: null,
    ...overrides,
  });

  it('draws a chip per emoji with its count and who reacted', () => {
    render(<ReactionStrip reactions={reactions()} message={MESSAGE} send={vi.fn()} />);
    expect(screen.getByText('👍 2')).toHaveAttribute('title', 'Priya\nSam');
    expect(screen.getByText('🎉')).toBeInTheDocument();
  });

  it('sends the emoji picked and closes the picker', async () => {
    const send = vi.fn();
    render(<ReactionStrip reactions={reactions()} message={MESSAGE} send={send} />);
    await userEvent.click(screen.getByRole('button', { name: 'Add reaction' }));
    await userEvent.click(screen.getByRole('button', { name: 'Heart' }));
    expect(send).toHaveBeenCalledWith({ type: 'Message', id: MESSAGE, action: { kind: 'react', emoji: '❤️' } });
    expect(screen.queryByRole('button', { name: 'Heart' })).toBeNull();
  });

  it('turns off an emoji the person already sent, and Escape closes the picker', async () => {
    render(<ReactionStrip reactions={reactions()} message={MESSAGE} send={vi.fn()} />);
    await userEvent.click(screen.getByRole('button', { name: 'Add reaction' }));
    expect(screen.getByRole('button', { name: 'Celebrate' })).toBeDisabled();
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('button', { name: 'Celebrate' })).toBeNull();
  });

  it('"More reactions…" sends what was typed, and nothing blank', async () => {
    const send = vi.fn();
    render(<ReactionStrip reactions={reactions()} message={MESSAGE} send={send} />);
    await userEvent.click(screen.getByRole('button', { name: 'Add reaction' }));
    await userEvent.click(screen.getByRole('button', { name: 'More reactions…' }));
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled();
    await userEvent.type(screen.getByRole('textbox', { name: 'More reactions…' }), '🤝');
    await userEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(send).toHaveBeenCalledWith({ type: 'Message', id: MESSAGE, action: { kind: 'react', emoji: '🤝' } });
  });

  it('shows why the button is off and opens no picker', async () => {
    const off = reactions({
      button: { label: 'Add reaction', is_enabled: false, tooltip: "You can't react to a reaction", emoji: quick, more_label: 'More reactions…' },
    });
    render(<ReactionStrip reactions={off} message={MESSAGE} send={vi.fn()} />);
    const button = screen.getByRole('button', { name: 'Add reaction' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
    expect(button).toHaveAttribute('title', "You can't react to a reaction");
    await userEvent.click(button);
    expect(screen.queryByRole('group', { name: 'Add reaction' })).toBeNull();
  });

  it('keeps the off button focusable and describes it with the reason', async () => {
    const off = reactions({
      button: { label: 'Add reaction', is_enabled: false, tooltip: "You can't react to a reaction", emoji: quick, more_label: 'More reactions…' },
    });
    render(<ReactionStrip reactions={off} message={MESSAGE} send={vi.fn()} />);
    await userEvent.tab();
    const button = screen.getByRole('button', { name: 'Add reaction' });
    expect(button).toHaveFocus();
    expect(button).toHaveAccessibleDescription("You can't react to a reaction");
  });

  it('shows nothing for a message with no chips and no button', () => {
    const { container } = render(
      <ReactionStrip reactions={reactions({ chips: [], button: null })} message={MESSAGE} send={vi.fn()} />,
    );
    expect(container).toBeEmptyDOMElement();
  });
});
