import { useEffect, useState } from 'react';

import { ExtensionFrame } from '../../src/extension';
import type { ComposerToolProps, ExtensionPageProps, PreferencesPageProps, ReaderBarProps, WebExtension } from '../../src/extension';

/** What the Rust side forwards to this page. */
interface Pong {
  type: 'Pong';
  n: number;
}

function isPong(payload: unknown): payload is Pong {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Pong';
}

/** What the rules were told of the own addresses and the network, and
 * whether echo takes every invitation. */
interface Facts {
  type: 'Facts';
  addresses: string[];
  online: boolean | null;
  takesInvites: boolean;
}

function isFacts(payload: unknown): payload is Facts {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Facts';
}

/** Over the app's cap on a page request (64 KiB), with a planted text the
 * app's reply must never quote. */
const OVER_CAP_PAD = 'a'.repeat(70 * 1024);

/** The "Echo" Preferences page: a button that pings the Rust side and shows
 * what comes back; what the rules were told of the own addresses and the
 * network; the focus the rules opened it with; "Echo takes invites"; a file
 * picked by the host side; two requests the app refuses, with the
 * reason it gives; and Help opened at its own guide section, at a bundled
 * topic, and at text that is no section. */
// eslint-disable-next-line max-lines-per-function
function EchoPage({ host, focus }: PreferencesPageProps) {
  const [sent, setSent] = useState(0);
  const [answer, setAnswer] = useState('');
  const [facts, setFacts] = useState<Facts | null>(null);
  const [refused, setRefused] = useState<string[]>([]);

  useEffect(() => {
    const stop = host.subscribe((payload) => {
      if (isPong(payload)) setAnswer(`Pong ${payload.n}`);
      if (isFacts(payload)) setFacts(payload);
    });
    const stopRefusals = host.onRefused?.((reason) => setRefused((shown) => [...shown, reason]));
    host.send({ type: 'GetState' });
    return () => {
      stop();
      stopRefusals?.();
    };
  }, [host]);

  const ping = () => {
    const n = sent + 1;
    setSent(n);
    host.send({ type: 'Ping', n });
  };

  return (
    <section className="echo-page">
      <button type="button" className="echo-ping" onClick={ping}>
        Ping
      </button>{' '}
      <button type="button" className="echo-host-ask" onClick={() => host.send({ type: 'AskHost' })}>
        Echo host
      </button>{' '}
      <button type="button" className="echo-pick" onClick={() => host.send({ type: 'PickFile' })}>
        Echo pick
      </button>{' '}
      <button
        type="button"
        className="echo-too-large"
        onClick={() => host.send({ type: 'Ping', n: 0, secret: 'pw-PLANTED', pad: OVER_CAP_PAD })}
      >
        Echo too large
      </button>{' '}
      <button type="button" className="echo-unreadable" onClick={() => host.send({ type: 'Nonsense', secret: 'pw-PLANTED' })}>
        Echo unreadable
      </button>{' '}
      <button type="button" className="echo-help" onClick={() => host.openHelp?.('echo-guide')}>
        Echo help
      </button>{' '}
      <button type="button" className="echo-help-topic" onClick={() => host.openHelp?.('rules')}>
        Echo help topic
      </button>{' '}
      <button type="button" className="echo-help-unknown" onClick={() => host.openHelp?.('javascript:alert(1)')}>
        Echo help unknown
      </button>
      <p className="echo-refused">{refused.length > 0 ? `Echo refused: ${refused.join(', ')}` : ''}</p>
      <p className="echo-answer" role="status">
        {answer}
      </p>
      <p className="echo-addresses">{facts ? `Echo addresses: ${facts.addresses.join(', ')}` : ''}</p>
      <p className="echo-online">{facts && facts.online !== null ? `Echo online: ${facts.online ? 'yes' : 'no'}` : ''}</p>
      <p className="echo-focus">{focus ? `Echo focus: ${focus.focus} (${focus.number})` : 'Echo focus: none'}</p>
      <label>
        <input
          type="checkbox"
          className="echo-take-invites"
          checked={facts?.takesInvites ?? false}
          onChange={(event) => host.send({ type: 'SetTakeInvites', on: event.target.checked })}
        />{' '}
        Echo takes invites
      </label>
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

/** Which message the reader bar is for, if any. */
interface BarState {
  type: 'Bar';
  message: number | null;
}

/** Whether the group's switch is on. */
interface SwitchState {
  type: 'Switch';
  on: boolean;
}

function isBarState(payload: unknown): payload is BarState {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Bar';
}

function isSwitchState(payload: unknown): payload is SwitchState {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Switch';
}

/** The reader bar: shown while the open message is the one Rust named. */
function EchoBar({ host, messageId }: ReaderBarProps) {
  const [named, setNamed] = useState<number | null>(null);

  useEffect(() => {
    const stop = host.subscribe((payload) => {
      if (isBarState(payload)) setNamed(payload.message);
    });
    host.send({ type: 'GetState' });
    return stop;
  }, [host]);

  if (named === null || named !== messageId) return null;
  return (
    <div className="echo-bar" role="region" aria-label="Echo bar">
      Echo bar{' '}
      <button type="button" className="echo-bar-run" onClick={() => host.toast('Echo bar ran')}>
        Run echo
      </button>{' '}
      <button type="button" className="echo-bar-notify" onClick={() => host.send({ type: 'Notify' })}>
        Echo notify
      </button>
    </div>
  );
}

/** The group under General: a switch that shows only what Rust says. */
function EchoGroup({ host }: ExtensionPageProps) {
  const [isOn, setOn] = useState(false);

  useEffect(() => {
    const stop = host.subscribe((payload) => {
      if (isSwitchState(payload)) setOn(payload.on);
    });
    host.send({ type: 'GetState' });
    return stop;
  }, [host]);

  return (
    <section className="prefs-group echo-group">
      <div className="prefs-group-header">
        <h3 className="prefs-group-title">Echo group</h3>
      </div>
      <label>
        <input
          type="checkbox"
          role="switch"
          className="echo-switch"
          checked={isOn}
          onChange={(event) => host.send({ type: 'SetSwitch', on: event.target.checked })}
        />{' '}
        Echo switch
      </label>
    </section>
  );
}

/** The group under Composing: only its words, to show that a tab other than General mounts groups. */
function EchoComposingGroup() {
  return (
    <section className="prefs-group echo-composing-group">
      <div className="prefs-group-header">
        <h3 className="prefs-group-title">Echo composing group</h3>
      </div>
    </section>
  );
}

/** What "Echo tool" sends: the body's length for one composer, never the body. */
interface ToolState {
  type: 'Tool';
  composer: number;
  length: number;
}

function isToolState(payload: unknown): payload is ToolState {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Tool';
}

/** The panel in a composer: nothing until its own composer's tool ran, then
 * the body's length and "Echo upper". Patches for other composers are left. */
function EchoComposerTool({ host, composerId }: ComposerToolProps) {
  const [length, setLength] = useState<number | null>(null);

  useEffect(
    () =>
      host.subscribe((payload) => {
        if (isToolState(payload) && payload.composer === composerId) setLength(payload.length);
      }),
    [host, composerId],
  );

  if (length === null) return null;
  return (
    <div className="echo-tool" role="region" aria-label="Echo tool">
      <span className="echo-tool-length">Echo body length: {length}</span>{' '}
      <input className="echo-tool-note" aria-label="Echo note" />{' '}
      <button type="button" className="echo-upper" onClick={() => host.runComposerTool(composerId, 'tool', { type: 'Upper' })}>
        Echo upper
      </button>{' '}
      <button type="button" className="echo-tool-close" onClick={() => setLength(null)}>
        Close
      </button>
    </div>
  );
}

/** How often the rules were told the space was shown and left. */
interface SpaceState {
  type: 'Space';
  shown: number;
  left: number;
}

function isSpaceState(payload: unknown): payload is SpaceState {
  return typeof payload === 'object' && payload !== null && (payload as { type?: unknown }).type === 'Space';
}

/** The "Echo space": what its rules were told, and a button that toasts. */
function EchoSpace({ host }: ExtensionPageProps) {
  const [told, setTold] = useState<SpaceState | null>(null);

  useEffect(() => {
    const stop = host.subscribe((payload) => {
      if (isSpaceState(payload)) setTold(payload);
    });
    host.send({ type: 'GetSpace' });
    return stop;
  }, [host]);

  return (
    <section className="echo-space">
      <h2>Echo space</h2>
      <p className="echo-space-told" role="status">
        {told ? `Echo space told: shown ${told.shown}, left ${told.left}` : ''}
      </p>
      <button type="button" className="echo-space-toast" onClick={() => host.toast('Echo space shown')}>
        Echo toast
      </button>{' '}
      <button type="button" className="echo-space-activity" onClick={() => host.send({ type: 'ShowActivity' })}>
        Echo activity
      </button>{' '}
      <button type="button" className="echo-open-page" onClick={() => host.send({ type: 'OpenPage' })}>
        Echo settings
      </button>
      <div className="echo-space-document" style={{ height: 260 }}>
        <ExtensionFrame host={host} id="hostile" title="Echo document" />
      </div>
    </section>
  );
}

export const echo: WebExtension = {
  name: 'echo',
  preferencesPages: { echo: EchoPage },
  overlays: EchoOverlay,
  readerBars: EchoBar,
  preferencesGroups: { group: EchoGroup, composing: EchoComposingGroup },
  composerTools: EchoComposerTool,
  spaces: { space: EchoSpace },
};
