import { describe, expect, it } from 'vitest';

import { composerOfWindow, messageOfWindow } from './windowRole';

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

describe('messageOfWindow', () => {
  it('names the message of a message window', () => {
    expect(messageOfWindow('message-42-1')).toBe(42);
    expect(messageOfWindow('message-7-12')).toBe(7);
  });

  it('is null for the main window, composer windows and malformed labels', () => {
    for (const label of ['main', 'composer-42-1', 'message-', 'message-42', 'message-4x-1', 'message--1', 'message-1-2-3', 'xmessage-7-1', '']) {
      expect(messageOfWindow(label)).toBeNull();
    }
  });
});
