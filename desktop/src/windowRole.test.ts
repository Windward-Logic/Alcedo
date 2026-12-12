import { describe, expect, it } from 'vitest';

import { composerOfWindow } from './windowRole';

describe('composerOfWindow', () => {
  it('names the message of a composer window', () => {
    expect(composerOfWindow('composer-42-1')).toBe(42);
    expect(composerOfWindow('composer-42-17')).toBe(42);
  });

  it('is the main window for every other label', () => {
    for (const label of ['main', 'composer-', 'composer-42', 'composer-4x-1', 'composer--1', 'composer-1-', 'composer-1-2-3', 'xcomposer-7-1', '']) {
      expect(composerOfWindow(label)).toBeNull();
    }
  });
});
