import { afterEach, expect, it } from 'vitest';

import { setLanguage } from '../i18n/t';
import { readerDateLabel, rowDateLabel } from './dates';

afterEach(() => setLanguage('en'));

// Monday 2026-12-14 at local noon, so every time zone agrees on the day.
const monday = { kind: 'weekday', utc_ms: new Date(2026, 11, 14, 12).getTime() } as const;

it('names the weekday in the app language, not the browser one', () => {
  setLanguage('en');
  expect(rowDateLabel(monday)).toBe('Mon');
  setLanguage('de');
  expect(rowDateLabel(monday)).toMatch(/^Mo/);
  setLanguage('fr');
  expect(rowDateLabel(monday)).toMatch(/^lun/);
});

it('names the month in the app language in the reader header', () => {
  setLanguage('es');
  expect(readerDateLabel(monday)).toContain('dic');
});
