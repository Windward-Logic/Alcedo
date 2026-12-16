import { useEffect, useState } from 'react';

import type { ExtensionPageProps, WebExtension } from '../../src/extension';

/** What the Rust side forwards to this page. */
interface Pong {
  type: 'Pong';
  n: number;
}

function isPong(payload: unknown): payload is Pong {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Pong';
}

/** The "Echo" Preferences page: a button that pings the Rust side and shows what comes back. */
function EchoPage({ host }: ExtensionPageProps) {
  const [sent, setSent] = useState(0);
  const [answer, setAnswer] = useState('');

  useEffect(
    () =>
      host.subscribe((payload) => {
        if (isPong(payload)) setAnswer(`Pong ${payload.n}`);
      }),
    [host],
  );

  const ping = () => {
    const n = sent + 1;
    setSent(n);
    host.send({ type: 'Ping', n });
  };

  return (
    <section className="echo-page">
      <button type="button" className="echo-ping" onClick={ping}>
        Ping
      </button>
      <p className="echo-answer" role="status">
        {answer}
      </p>
    </section>
  );
}

/** What "Save as echo…" sends. */
interface SaveEcho {
  type: 'SaveEcho';
  query: string;
}

function isSaveEcho(payload: unknown): payload is SaveEcho {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'SaveEcho';
}

/** The overlay: nothing until a search is saved, then its query and Close. */
function EchoOverlay({ host }: ExtensionPageProps) {
  const [query, setQuery] = useState<string | null>(null);

  useEffect(
    () =>
      host.subscribe((payload) => {
        if (isSaveEcho(payload)) setQuery(payload.query);
      }),
    [host],
  );

  if (query === null) return null;
  return (
    <div className="dialog-backdrop">
      <div className="dialog echo-save" role="dialog" aria-label="Echo save">
        <p className="echo-save-text">Echo save: {query}</p>
        <div className="dialog-buttons">
          <button type="button" className="echo-save-close" onClick={() => setQuery(null)}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}

export const echo: WebExtension = {
  name: 'echo',
  preferencesPages: { echo: EchoPage },
  overlays: EchoOverlay,
};
