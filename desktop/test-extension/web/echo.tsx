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

export const echo: WebExtension = {
  name: 'echo',
  preferencesPages: { echo: EchoPage },
};
