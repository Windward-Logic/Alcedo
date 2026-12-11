import { useEffect, useRef, useState } from 'react';

import type { StatusDto } from '../bindings/StatusDto';
import { Icon } from './Icon';

/** GNOME keeps the spinner for at least this long, so a sync that ends at
 * once does not flash. */
const MIN_BUSY_MS = 1000;
/** How often Rust is asked to word "Last sync …" again. */
const CLOCK_MS = 30_000;

interface Props {
  status: StatusDto;
  /** Runs a command from Rust's action table. */
  onRun(id: string): void;
  onRefreshClock(): void;
}

/** Sync state, folder, counts, position and last sync, in GNOME's order.
 * Rust writes every word; the state at the left opens the activity log. */
export function StatusBar({ status, onRun, onRefreshClock }: Props) {
  useEffect(() => {
    const timer = window.setInterval(onRefreshClock, CLOCK_MS);
    return () => window.clearInterval(timer);
  }, [onRefreshClock]);
  const busy = useHeldBusy(status.sync_busy);
  return (
    <footer className="status-bar">
      <button type="button" className="status-activity" title={status.sync_tip} onClick={() => onRun('win.activity-log')}>
        {busy && <span className="status-spinner" aria-hidden="true" />}
        <span className="status-sync">{status.sync_text}</span>
      </button>
      <span className="status-sep" />
      <span className="status-folder">
        <Icon name="other" />
        {status.folder_text}
      </span>
      <span className="status-sep" />
      <span className="status-stats">{status.stats_text}</span>
      <span className="status-spacer" />
      {status.selection_text && (
        <>
          <span className="status-selection">{status.selection_text}</span>
          <span className="status-sep" />
        </>
      )}
      <span className="status-last-sync">{status.last_sync_text}</span>
    </footer>
  );
}

/** `busy`, except that it stays on until `MIN_BUSY_MS` after it began. */
function useHeldBusy(busy: boolean): boolean {
  const [held, setHeld] = useState(false);
  const since = useRef(0);
  useEffect(() => {
    if (busy) {
      since.current = Date.now();
      // `busy` itself shows the spinner at once; `held` carries it past the end.
      const timer = window.setTimeout(() => setHeld(true), 0);
      return () => window.clearTimeout(timer);
    }
    const timer = window.setTimeout(() => setHeld(false), Math.max(0, MIN_BUSY_MS - (Date.now() - since.current)));
    return () => window.clearTimeout(timer);
  }, [busy]);
  return busy || held;
}
