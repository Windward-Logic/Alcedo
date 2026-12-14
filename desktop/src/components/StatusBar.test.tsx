import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { StatusDto } from '../bindings/StatusDto';
import { StatusBar } from './StatusBar';

const status: StatusDto = {
  folder_text: 'Inbox',
  stats_text: '34 messages · 11 unread',
  selection_text: '2 of 34',
  sync_text: 'Ready',
  sync_busy: false,
  last_sync_text: 'Last sync just now',
  sync_tip: 'Activity log',
  network: null,
};

function bar(shown: StatusDto, onRun = vi.fn(), onRefreshClock = vi.fn()) {
  const view = render(<StatusBar status={shown} onRun={onRun} onRefreshClock={onRefreshClock} />);
  const again = (next: StatusDto) =>
    view.rerender(<StatusBar status={next} onRun={onRun} onRefreshClock={onRefreshClock} />);
  return { onRun, onRefreshClock, again, view };
}

describe('StatusBar', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('shows what Rust wrote, with the sync state as the way into the activity log', async () => {
    vi.useRealTimers();
    const { onRun } = bar(status);
    expect(screen.getByText('34 messages · 11 unread')).toBeVisible();
    expect(screen.getByText('2 of 34')).toBeVisible();
    expect(screen.getByText('Last sync just now')).toBeVisible();
    const button = screen.getByRole('button', { name: 'Ready' });
    expect(button).toHaveAttribute('title', 'Activity log');
    await userEvent.click(button);
    expect(onRun).toHaveBeenCalledWith('win.activity-log');
  });

  it('asks Rust to word the last sync again every half minute', () => {
    const { onRefreshClock } = bar(status);
    expect(onRefreshClock).not.toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(60_000));
    expect(onRefreshClock).toHaveBeenCalledTimes(2);
  });

  it('keeps the spinner for a second after a sync that ended at once', () => {
    const { again, view } = bar({ ...status, sync_busy: true, sync_text: 'Syncing…' });
    expect(view.container.querySelector('.status-spinner')).not.toBeNull();
    act(() => vi.advanceTimersByTime(200));
    again(status);
    expect(view.container.querySelector('.status-spinner')).not.toBeNull();
    act(() => vi.advanceTimersByTime(900));
    expect(view.container.querySelector('.status-spinner')).toBeNull();
  });

  it('shows no spinner while nothing syncs', () => {
    const { view } = bar(status);
    expect(view.container.querySelector('.status-spinner')).toBeNull();
  });

  it('shows no network icon while Rust knows no network state', () => {
    bar(status);
    expect(screen.queryByRole('img')).toBeNull();
  });

  it("names the network state with Rust's words, last in the bar", () => {
    const { view, again } = bar({ ...status, network: { state: 'offline', caption: 'Offline' } });
    const icon = screen.getByRole('img', { name: 'Offline' });
    expect(icon).toHaveAttribute('title', 'Offline');
    expect(view.container.querySelector('.status-bar')?.lastElementChild).toBe(icon);

    again({ ...status, network: { state: 'portal', caption: 'Captive portal' } });
    expect(screen.getByRole('img', { name: 'Captive portal' })).toHaveClass('status-network-portal');
    expect(screen.queryByRole('img', { name: 'Offline' })).toBeNull();
  });
});
