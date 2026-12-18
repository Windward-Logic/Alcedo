import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ToastDto } from '../bindings/ToastDto';
import { Toasts } from './Toasts';

const moved: ToastDto = { id: 3, text: 'Moved to Trash.', undo: true, undo_label: 'Undo', action_label: null, timeout_ms: 8000, window: null, message_window: null };
const running: ToastDto = { id: 2, text: 'Deleting…', undo: false, undo_label: '', action_label: null, timeout_ms: null, window: null, message_window: null };

describe('Toasts', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('offers undo only where Rust says so', () => {
    const onUndo = vi.fn();
    render(<Toasts toasts={[running, moved]} onUndo={onUndo} onAction={vi.fn()} onDismiss={vi.fn()} />);
    expect(screen.getAllByRole('button', { name: 'Undo' })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(onUndo).toHaveBeenCalledOnce();
  });

  it('names the toast whose Undo was clicked', () => {
    const onUndo = vi.fn();
    const held: ToastDto = { id: 7, text: 'Sending in 5 seconds', undo: true, undo_label: 'Undo', action_label: null, timeout_ms: null, window: null, message_window: null };
    render(<Toasts toasts={[moved, held]} onUndo={onUndo} onAction={vi.fn()} onDismiss={vi.fn()} />);
    const [, second] = screen.getAllByRole('button', { name: 'Undo' });
    fireEvent.click(second!);
    expect(onUndo).toHaveBeenCalledWith(7);
  });

  it('shows the second button only where Rust gives it words, and names its toast', () => {
    const onAction = vi.fn();
    const added: ToastDto = { ...running, id: 11, text: 'sam@mail.example added', action_label: 'Open inbox', timeout_ms: 8000 };
    render(<Toasts toasts={[running, added]} onUndo={vi.fn()} onAction={onAction} onDismiss={vi.fn()} />);
    expect(screen.getAllByRole('button', { name: 'Open inbox' })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Open inbox' }));
    expect(onAction.mock.calls).toEqual([[11]]);
  });

  it('the_toast_shows_the_extensions_button_label_as_text', () => {
    const onAction = vi.fn();
    const markup = '<img src=x onerror="window.pwned = 1"><b>Show</b>';
    const added: ToastDto = { ...running, id: 12, text: 'Added to Work', action_label: markup, timeout_ms: 8000 };
    const { container } = render(<Toasts toasts={[added]} onUndo={vi.fn()} onAction={onAction} onDismiss={vi.fn()} />);
    // The label is the button's text, whatever it holds: nothing is parsed.
    const button = screen.getByRole('button', { name: markup });
    expect(button.textContent).toBe(markup);
    expect(container.querySelector('img, b')).toBeNull();
    expect((window as unknown as { pwned?: number }).pwned).toBeUndefined();
    fireEvent.click(button);
    expect(onAction.mock.calls).toEqual([[12]]);
  });

  it('dismisses a timed toast after its time, even when redrawn meanwhile', () => {
    const onDismiss = vi.fn();
    const props = { onUndo: vi.fn(), onAction: vi.fn(), onDismiss };
    const { rerender } = render(<Toasts toasts={[running, moved]} {...props} />);
    act(() => vi.advanceTimersByTime(5000));
    rerender(<Toasts toasts={[running, { ...moved }]} {...props} />);
    act(() => vi.advanceTimersByTime(2999));
    expect(onDismiss).not.toHaveBeenCalled();
    act(() => vi.advanceTimersByTime(1));
    expect(onDismiss.mock.calls).toEqual([[moved.id]]);
  });

  it('keeps a toast without a time until it is closed', () => {
    const onDismiss = vi.fn();
    render(<Toasts toasts={[running]} onUndo={vi.fn()} onAction={vi.fn()} onDismiss={onDismiss} />);
    act(() => vi.advanceTimersByTime(60_000));
    expect(onDismiss).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(onDismiss).toHaveBeenCalledWith(running.id);
  });
});
