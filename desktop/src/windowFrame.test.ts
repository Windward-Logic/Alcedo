import { describe, expect, it, vi } from 'vitest';

import type { WindowFrame } from './ipc/types';
import { fakeIpc } from './test/fakeIpc';
import { applyWindowFrame, watchWindowFrame } from './windowFrame';

const rounded: WindowFrame = { rounded: true, radius_px: 15, maximized: false, buttons: null };
const square: WindowFrame = { ...rounded, rounded: false };

describe('window corners', () => {
  it('marks the page rounded with the frame radius', () => {
    const root = document.createElement('div');
    applyWindowFrame(rounded, root);
    expect(root.dataset.frame).toBe('rounded');
    expect(root.style.getPropertyValue('--window-radius')).toBe('15px');
  });

  it('follows the window from its first state through later changes', async () => {
    const { ipc } = fakeIpc();
    let tell: (frame: WindowFrame) => void = () => {};
    ipc.windowFrame.mockResolvedValue(rounded);
    ipc.onWindowFrame.mockImplementation(async (onFrame) => {
      tell = onFrame;
      return () => {};
    });
    const onFrame = vi.fn();
    watchWindowFrame(ipc, onFrame);
    await vi.waitFor(() => expect(onFrame).toHaveBeenLastCalledWith(rounded));
    tell(square);
    expect(onFrame).toHaveBeenLastCalledWith(square);
  });

  it('stops listening when stopped', async () => {
    const { ipc } = fakeIpc();
    const unlisten = vi.fn();
    let tell: (frame: WindowFrame) => void = () => {};
    ipc.onWindowFrame.mockImplementation(async (onFrame) => {
      tell = onFrame;
      return unlisten;
    });
    const onFrame = vi.fn();
    const stop = watchWindowFrame(ipc, onFrame);
    await vi.waitFor(() => expect(onFrame).toHaveBeenCalledTimes(1));
    stop();
    tell(rounded);
    expect(unlisten).toHaveBeenCalled();
    expect(onFrame).toHaveBeenCalledTimes(1);
  });
});
