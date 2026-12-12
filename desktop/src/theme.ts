// The mail canvas follows the app theme: the colours Rust needs to adapt
// dark-mode mail are read from the CSS variables and sent as #rrggbb.
import { useSyncExternalStore } from 'react';

import type { ThemePaintDto } from './bindings/ThemePaintDto';

const DARK_QUERY = '(prefers-color-scheme: dark)';

/** `rgb(r, g, b)` or `rgba(…)` as `#rrggbb`; anything else gives `fallback`. */
export function cssColourToHex(colour: string, fallback: string): string {
  const trimmed = colour.trim();
  if (/^#[0-9a-f]{6}$/i.test(trimmed)) return trimmed.toLowerCase();
  const match = /^rgba?\((\d+)[,\s]+(\d+)[,\s]+(\d+)/i.exec(trimmed);
  if (!match) return fallback;
  return (
    '#' +
    match
      .slice(1, 4)
      .map((part) => Math.min(255, Number(part)).toString(16).padStart(2, '0'))
      .join('')
  );
}

export function currentPaint(root: HTMLElement = document.documentElement): ThemePaintDto {
  const style = getComputedStyle(root);
  const dark = window.matchMedia(DARK_QUERY).matches;
  return {
    dark,
    canvas: cssColourToHex(style.getPropertyValue('--view-bg'), dark ? '#1d1d20' : '#ffffff'),
    text: cssColourToHex(style.getPropertyValue('--view-fg'), dark ? '#ffffff' : '#1e1e1e'),
    link: cssColourToHex(style.getPropertyValue('--link'), dark ? '#78aeed' : '#1c71d8'),
  };
}

/** Call `onChange` now and whenever the OS switches light/dark. */
export function watchTheme(onChange: (paint: ThemePaintDto) => void): () => void {
  const query = window.matchMedia(DARK_QUERY);
  const send = () => onChange(currentPaint());
  send();
  query.addEventListener('change', send);
  return () => query.removeEventListener('change', send);
}

function subscribeToScheme(onChange: () => void): () => void {
  const query = window.matchMedia(DARK_QUERY);
  query.addEventListener('change', onChange);
  return () => query.removeEventListener('change', onChange);
}

/** Whether the OS asks for dark colours, as it is now. */
export function useDarkScheme(): boolean {
  return useSyncExternalStore(subscribeToScheme, () => window.matchMedia(DARK_QUERY).matches);
}
