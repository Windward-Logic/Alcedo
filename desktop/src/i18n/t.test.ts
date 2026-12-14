import { afterEach, describe, expect, it } from 'vitest';

import { currentLanguage, setLanguage, t, tm, translateMarked } from './t';

afterEach(() => setLanguage('en'));

describe('t', () => {
  it('shows the English text in English', () => {
    expect(t('Reactions')).toBe('Reactions');
  });

  it.each([
    ['de', 'Reaktionen'],
    ['es', 'Reacciones'],
    ['fr', 'Réactions'],
    ['it', 'Reazioni'],
  ] as const)('shows the %s catalogue', (language, expected) => {
    setLanguage(language);
    expect(t('Reactions')).toBe(expected);
  });

  it('falls back to English for text no catalogue has', () => {
    setLanguage('de');
    expect(t('Not in any catalogue')).toBe('Not in any catalogue');
  });

  it('does not find inherited object keys', () => {
    setLanguage('de');
    expect(t('constructor')).toBe('constructor');
  });

  it('fills placeholders after translating, and keeps unknown ones', () => {
    setLanguage('de');
    expect(t('You already reacted with {emoji}', { emoji: '👍' })).toContain('👍');
    expect(t('Hello {name} {other}', { name: 'Ann' })).toBe('Hello Ann {other}');
  });

  it('translates marked table text where it is shown', () => {
    const marked = tm('Thumbs up');
    expect(marked).toBe('Thumbs up');
    setLanguage('fr');
    expect(translateMarked(marked)).not.toBe('Thumbs up');
  });

  it('remembers the language it was given', () => {
    setLanguage('it');
    expect(currentLanguage()).toBe('it');
  });
});
