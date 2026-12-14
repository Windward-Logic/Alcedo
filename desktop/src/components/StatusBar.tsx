import { useEffect, useRef, useState } from 'react';

import type { NetworkDto } from '../bindings/NetworkDto';
import type { NetworkStateDto } from '../bindings/NetworkStateDto';
import type { StatusDto } from '../bindings/StatusDto';
import { Icon } from './Icon';
import './StatusBar.css';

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

/** Sync state, folder, counts, position, last sync and the network, in
 * GNOME's order. Rust writes every word; the state at the left opens the
 * activity log. */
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
      {status.network && <NetworkIcon network={status.network} />}
    </footer>
  );
}

/** Line art in the manner of GNOME's network icons: both arrows when
 * online; faded arrows under a mark when not (GNOME draws Local with the
 * Offline icon too); faded signal bars with three dots behind a sign-in
 * page. */
const ARROWS = 'M2.5 5h10M10 2.5L12.5 5 10 7.5M13.5 11h-10M6 8.5L3.5 11 6 13.5';
const ARROWS_UNDER_A_MARK = 'M2.5 5h9M9.5 2.5L12 5 9.5 7.5M8 10.5H3.5M6 8L3.5 10.5 6 13';
const BARS = 'M3 13.5v-2M6.3 13.5v-4M9.7 13.5v-6M13 13.5v-8';
const CROSS = 'M10.5 10.5l3 3M13.5 10.5l-3 3';

function networkArt(state: NetworkStateDto) {
  switch (state) {
    case 'online':
      return <path d={ARROWS} />;
    case 'limited':
      return (
        <>
          <path className="status-network-faded" d={ARROWS_UNDER_A_MARK} />
          <circle className="status-network-badge" cx="11.5" cy="11.5" r="3.5" stroke="none" />
          <path className="status-network-badge-mark" d="M10 11.5h3" />
        </>
      );
    case 'portal':
      return (
        <>
          <path className="status-network-faded" d={BARS} />
          <g stroke="none" fill="currentColor">
            <circle cx="4.5" cy="5" r="1.4" />
            <circle cx="8" cy="5" r="1.4" />
            <circle cx="11.5" cy="5" r="1.4" />
          </g>
        </>
      );
    case 'local':
    case 'offline':
      return (
        <>
          <path className="status-network-faded" d={ARROWS_UNDER_A_MARK} />
          <path d={CROSS} />
        </>
      );
  }
}

/** The network state as an icon, its words as tooltip and name (GNOME
 * labels the icon the same way). */
function NetworkIcon({ network }: { network: NetworkDto }) {
  return (
    <span
      className={`status-network status-network-${network.state}`}
      role="img"
      aria-label={network.caption}
      title={network.caption}
    >
      <svg
        viewBox="0 0 16 16"
        width="12"
        height="12"
        aria-hidden="true"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        {networkArt(network.state)}
      </svg>
    </span>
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
