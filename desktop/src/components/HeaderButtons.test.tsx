import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { HeaderButtonDto } from '../bindings/HeaderButtonDto';
import { MailToolbar } from './HeaderButtons';

const button = (action: string, label: string, over: Partial<HeaderButtonDto> = {}): HeaderButtonDto => ({
  action,
  label,
  tooltip: label,
  icon: 'reply',
  enabled: true,
  menu_label: null,
  ...over,
});

function renderToolbar(buttons: HeaderButtonDto[]) {
  const onRun = vi.fn();
  const onOpenMenu = vi.fn();
  render(<MailToolbar label="Message actions" buttons={buttons} onRun={onRun} onOpenMenu={onOpenMenu} />);
  return { onRun, onOpenMenu };
}

describe('MailToolbar', () => {
  it('runs the action of the button pressed', () => {
    const { onRun } = renderToolbar([button('win.mail-reply', 'Reply')]);
    fireEvent.click(screen.getByRole('button', { name: 'Reply' }));
    expect(onRun).toHaveBeenCalledWith('win.mail-reply');
  });

  it('gives only a button that has a menu an arrow, which opens that menu under itself', () => {
    const { onOpenMenu } = renderToolbar([
      button('win.mail-reply', 'Reply', { menu_label: 'More reply options' }),
      button('win.mail-forward', 'Forward'),
    ]);
    expect(screen.getAllByRole('button', { name: 'More reply options' })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'More reply options' }));
    expect(onOpenMenu).toHaveBeenCalledWith('win.mail-reply', { x: expect.any(Number), y: expect.any(Number) });
  });

  it('turns the arrow off with its button, and does not call it "coming soon"', () => {
    renderToolbar([button('win.mail-reply', 'Reply', { menu_label: 'More reply options', enabled: false, tooltip: 'Reply (Ctrl+R)' })]);
    expect(screen.getByRole('button', { name: 'More reply options' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Reply' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Reply' })).toHaveAttribute('title', 'Reply (Ctrl+R)');
  });
});
