import { afterEach, describe, expect, it, vi } from 'vitest';

import type { AppearanceDto } from './bindings/AppearanceDto';
import { applyAppearance, watchSystemTheme } from './theme';

const GREEN_DARK: AppearanceDto = {
  theme: 'dark',
  accent: {
    accent: '#3a944a',
    accent_fg: '#ffffff',
    accent_soft: 'rgba(141, 230, 152, 0.2)',
    selected_row: '#2c3f31',
    badge_bg: 'rgba(141, 230, 152, 0.25)',
    badge_fg: '#8de698',
    link: '#8de698',
  },
  application_font_px: 18,
};

describe('applyAppearance', () => {
  it('sets the theme, every accent variable and the root text size from Rust', () => {
    const root = document.createElement('html');
    applyAppearance(GREEN_DARK, root);
    expect(root.dataset.theme).toBe('dark');
    expect(root.style.getPropertyValue('--accent')).toBe('#3a944a');
    expect(root.style.getPropertyValue('--accent-fg')).toBe('#ffffff');
    expect(root.style.getPropertyValue('--accent-soft')).toBe('rgba(141, 230, 152, 0.2)');
    expect(root.style.getPropertyValue('--selected-row')).toBe('#2c3f31');
    expect(root.style.getPropertyValue('--badge-bg')).toBe('rgba(141, 230, 152, 0.25)');
    expect(root.style.getPropertyValue('--badge-fg')).toBe('#8de698');
    expect(root.style.getPropertyValue('--link')).toBe('#8de698');
    expect(root.style.fontSize).toBe('18px');
  });

  it('goes back to light when Rust says so', () => {
    const root = document.createElement('html');
    applyAppearance(GREEN_DARK, root);
    applyAppearance({ ...GREEN_DARK, theme: 'light', application_font_px: 14 }, root);
    expect(root.dataset.theme).toBe('light');
    expect(root.style.fontSize).toBe('14px');
  });
});

describe('watchSystemTheme', () => {
  afterEach(() => vi.restoreAllMocks());

  it('reports the system answer now and on each switch, until stopped', () => {
    let listener: (() => void) | undefined;
    const query = {
      matches: true,
      addEventListener: (_: string, l: () => void) => (listener = l),
      removeEventListener: vi.fn(),
    };
    vi.spyOn(window, 'matchMedia').mockReturnValue(query as unknown as MediaQueryList);
    const seen: boolean[] = [];

    const stop = watchSystemTheme((dark) => seen.push(dark));
    query.matches = false;
    listener?.();
    stop();

    expect(seen).toEqual([true, false]);
    expect(query.removeEventListener).toHaveBeenCalledWith('change', listener);
  });
});
