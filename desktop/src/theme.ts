// The look of every window, as Rust resolved it (task 5.6): the theme as the
// root's data-theme, the accent's CSS variables and the root text size every
// rem is measured from. The page only asks the system whether it is dark and
// tells Rust; Rust answers `color-scheme: system` with it.
import { createContext, useContext, useLayoutEffect } from 'react';

import type { AccentPaintDto } from './bindings/AccentPaintDto';
import type { AppearanceDto } from './bindings/AppearanceDto';
import type { ThemeName } from './bindings/ThemeName';

const DARK_QUERY = '(prefers-color-scheme: dark)';

/** The CSS variable each of Rust's accent colours sets. */
const ACCENT_VARIABLES: Record<keyof AccentPaintDto, string> = {
  accent: '--accent',
  accent_fg: '--accent-fg',
  accent_soft: '--accent-soft',
  selected_row: '--selected-row',
  badge_bg: '--badge-bg',
  badge_fg: '--badge-fg',
  link: '--link',
};

/** Set `appearance` on `root`: the stylesheet does the rest. */
export function applyAppearance(appearance: AppearanceDto, root: HTMLElement = document.documentElement): void {
  root.dataset.theme = appearance.theme;
  for (const [field, variable] of Object.entries(ACCENT_VARIABLES) as [keyof AccentPaintDto, string][]) {
    root.style.setProperty(variable, appearance.accent[field]);
  }
  root.style.fontSize = `${appearance.application_font_px}px`;
}

/** Keep this window's root in step with Rust's appearance. A layout effect,
 * so a change never paints a frame in the old look. */
export function useAppearance(appearance: AppearanceDto | undefined): void {
  useLayoutEffect(() => {
    if (appearance) applyAppearance(appearance);
  }, [appearance]);
}

/** Call `onChange` now and whenever the system switches light and dark. */
export function watchSystemTheme(onChange: (dark: boolean) => void): () => void {
  const query = window.matchMedia(DARK_QUERY);
  const send = () => onChange(query.matches);
  send();
  query.addEventListener('change', send);
  return () => query.removeEventListener('change', send);
}

/** The theme in effect in this window, for frames that must be told it
 * (the compose editor). Provided by the window's root component. */
export const ThemeContext = createContext<ThemeName>('light');

export function useTheme(): ThemeName {
  return useContext(ThemeContext);
}
