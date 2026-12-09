import { describe, expect, it, vi } from 'vitest';

import type { WindowFrame } from './ipc/types';
import { fakeIpc } from './test/fakeIpc';
import { applyWindowFrame, watchWindowFrame } from './windowFrame';

const rounded: WindowFrame = { rounded: true, radius_px: 15 };
const square: WindowFrame = { rounded: false, radius_px: 15 };

describe('window corners', () => {
  it('marks the page rounded with the frame radius', () => {
    const root = document.createElement('div');
    applyWindowFrame(rounded, root);
    expect(root.dataset.frame).toBe('rounded');
    expect(root.style.getPropertyValue('--window-radius')).toBe('15px');
  });

  it('follows the window from its first state through later changes', async () => {
    const root = document.createElement('div');
    const { ipc } = fakeIpc();
    let tell: (frame: WindowFrame) => void = () => {};
    ipc.windowFrame.mockResolvedValue(rounded);
    ipc.onWindowFrame.mockImplementation(async (onFrame) => {
      tell = onFrame;
      return () => {};
    });
    watchWindowFrame(ipc, root);
    await vi.waitFor(() => expect(root.dataset.frame).toBe('rounded'));
    tell(square);
    expect(root.dataset.frame).toBe('square');
  });

  it('stops listening when stopped', async () => {
    const root = document.createElement('div');
    const { ipc } = fakeIpc();
    const unlisten = vi.fn();
    let tell: (frame: WindowFrame) => void = () => {};
    ipc.onWindowFrame.mockImplementation(async (onFrame) => {
      tell = onFrame;
      return unlisten;
    });
    const stop = watchWindowFrame(ipc, root);
    await vi.waitFor(() => expect(root.dataset.frame).toBe('square'));
    stop();
    tell(rounded);
    expect(unlisten).toHaveBeenCalled();
    expect(root.dataset.frame).toBe('square');
  });
});
