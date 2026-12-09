import { useEffect, useState } from 'react';

import type { StatusDto } from '../bindings/StatusDto';
import { lastSyncLabel } from '../state/dates';
import { Icon } from './Icon';

/** Folder, counts, position and last sync. Rust writes the text; only the
 * relative sync time is worded here, refreshed every half minute. */
export function StatusBar({ status }: { status: StatusDto }) {
  const now = useNow(30_000);
  return (
    <footer className="status-bar">
      <span className="status-folder">
        <Icon name="other" />
        {status.folder_text}
      </span>
      <span className="status-stats">{status.stats_text}</span>
      <span className="status-spacer" />
      {status.selection_text && <span className="status-selection">{status.selection_text}</span>}
      <span className={'status-sync' + (status.sync_busy ? ' busy' : '')}>
        {status.sync_busy && status.sync_text ? status.sync_text : lastSyncLabel(status.last_sync_utc_ms, now)}
      </span>
    </footer>
  );
}

function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), everyMs);
    return () => window.clearInterval(timer);
  }, [everyMs]);
  return now;
}
