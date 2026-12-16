// Which page a window shows, from the label Rust gave it. The labels are made
// in desktop/src-tauri/app/src/windows.rs; the capability file allows exactly
// "main", "composer-*" and "message-*".

const COMPOSER_WINDOW_PREFIX = 'composer-';
const MESSAGE_WINDOW_PREFIX = 'message-';

/** The message a composer window is for, or null for the main window (and any
 * label that is not exactly "composer-<message>-<opening>", both in digits). */
export function composerOfWindow(label: string): number | null {
  return numberedWindow(label, COMPOSER_WINDOW_PREFIX);
}

/** The message a message window shows, or null for any label that is not
 * exactly "message-<message>-<opening>", both in digits. */
export function messageOfWindow(label: string): number | null {
  return numberedWindow(label, MESSAGE_WINDOW_PREFIX);
}

function numberedWindow(label: string, prefix: string): number | null {
  if (!label.startsWith(prefix)) return null;
  const match = /^([0-9]{1,9})-[0-9]{1,10}$/.exec(label.slice(prefix.length));
  return match ? Number(match[1]) : null;
}
