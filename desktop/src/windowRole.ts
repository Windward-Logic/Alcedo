// Which page a window shows, from the label Rust gave it. The labels are made
// in desktop/src-tauri/src/windows.rs; the capability file allows exactly
// "main" and "composer-*".

const COMPOSER_WINDOW_PREFIX = 'composer-';

/** The message a composer window is for, or null for the main window (and any
 * label that is not exactly "composer-<message>-<opening>", both in digits). */
export function composerOfWindow(label: string): number | null {
  if (!label.startsWith(COMPOSER_WINDOW_PREFIX)) return null;
  const match = /^([0-9]{1,9})-[0-9]{1,10}$/.exec(label.slice(COMPOSER_WINDOW_PREFIX.length));
  return match ? Number(match[1]) : null;
}
