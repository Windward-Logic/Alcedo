import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import type { PreferencesGroupDto } from '../bindings/PreferencesGroupDto';
import type { PreferencesRowDto } from '../bindings/PreferencesRowDto';
import type { RowControlDto } from '../bindings/RowControlDto';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { accountPage, preferences } from '../test/preferencesFixture';
import { PreferencesDialog } from './PreferencesDialog';
import { TEXT_SAVE_MS } from './PreferencesTabs';

// The words are German, as Rust sends them in a German session: a control
// that drew its own words would fail these checks.
const TABS: PreferencesDto['tabs'] = [
  { tab: 'general', label: 'Allgemein' },
  { tab: 'appearance', label: 'Darstellung' },
  { tab: 'privacy', label: 'Datenschutz' },
  { tab: 'accounts', label: 'Konten' },
];

const row = (id: PreferencesRowDto['id'], title: string, control: RowControlDto, over: Partial<PreferencesRowDto> = {}) => ({
  id,
  title,
  subtitle: null,
  tooltip: null,
  enabled: true,
  control,
  ...over,
});

const GENERAL: PreferencesGroupDto[] = [
  {
    title: 'Schreibtisch',
    description: null,
    help: 'notifications',
    rows: [row('close_to_tray', 'In den Infobereich schließen', { kind: 'switch', on: false })],
  },
  {
    title: 'Bestätigungscodes',
    description: null,
    help: null,
    rows: [
      row('show_verification_codes', 'Bestätigungscodes anzeigen', { kind: 'switch', on: false }),
      row('cleanup_verification_codes', 'Nach dem Kopieren aufräumen', { kind: 'switch', on: false }, { enabled: false }),
    ],
  },
  {
    title: 'Automatisierung',
    description: null,
    help: 'rules',
    rows: [row('message_rules', 'Nachrichtenregeln', { kind: 'link' })],
  },
  {
    title: 'Aktivitätsprotokoll',
    description: null,
    help: null,
    rows: [row('activity_log_limit', 'Höchstzahl der Zeilen', { kind: 'number', value: 500, min: 50, max: 2000, step: 10 })],
  },
];

const APPEARANCE: PreferencesGroupDto[] = [
  {
    title: 'Thema',
    description: null,
    help: 'appearance',
    rows: [
      row('color_scheme', 'Farbschema', {
        kind: 'toggles',
        selected: 0,
        options: [
          { label: 'System', change: { key: 'color_scheme', value: 'system' } },
          { label: 'Hell', change: { key: 'color_scheme', value: 'light' } },
          { label: 'Dunkel', change: { key: 'color_scheme', value: 'dark' } },
        ],
      }),
    ],
  },
  {
    title: 'Akzentfarbe',
    description: null,
    help: null,
    rows: [
      row('accent_color', 'Akzentfarbe', {
        kind: 'swatches',
        selected: 0,
        swatches: [
          { label: 'Standard', tooltip: 'Standard', color: '#3584e4', is_default: true, change: { key: 'accent_color', value: 'default' } },
          { label: 'Blaugrün', tooltip: 'Blaugrün', color: '#2190a4', is_default: false, change: { key: 'accent_color', value: 'teal' } },
        ],
      }),
    ],
  },
  {
    title: 'Schriftgröße',
    description: null,
    help: null,
    rows: [row('reader_font_size', 'Leser', { kind: 'number', value: 24, min: 10, max: 24, step: 1 })],
  },
];

const PRIVACY: PreferencesGroupDto[] = [
  {
    title: 'Anhänge',
    description: 'Riskante Typen bleiben gespeichert.',
    help: null,
    rows: [row('risky_extensions', 'Riskante Endungen', { kind: 'text', text: 'exe, bat' })],
  },
  {
    title: 'Ausgehende E-Mail',
    description: null,
    help: null,
    rows: [
      row('send_delay', 'Senden rückgängig machen', {
        kind: 'choice',
        selected: 2,
        options: [
          { label: 'Aus', change: { key: 'send_delay_seconds', value: 0 } },
          { label: '5 Sekunden', change: { key: 'send_delay_seconds', value: 5 } },
          { label: '10 Sekunden', change: { key: 'send_delay_seconds', value: 10 } },
          { label: '20 Sekunden', change: { key: 'send_delay_seconds', value: 20 } },
        ],
      }),
      row('open_tracking', 'Öffnungsverfolgung', {
        kind: 'expander',
        rows: [
          row('insert_tracking_pixel', 'Zählpixel einfügen', { kind: 'switch', on: false }),
          row('tracking_pixel_url', 'Adresse des Zählpixels', { kind: 'text', text: '' }, { enabled: false }),
        ],
      }),
    ],
  },
];

function prefsOn(tab: PreferencesDto['tab'], groups: PreferencesGroupDto[]): PreferencesDto {
  return preferences({ tabs: TABS, tab, groups, labels: { ...preferences().labels, help: 'Hilfe' } });
}

function draw(dto: PreferencesDto) {
  const sent: Intent[] = [];
  const submit = vi.fn((intent: Intent) => {
    sent.push(intent);
    return Promise.resolve();
  });
  const show = (next: PreferencesDto) => (
    <IpcContext.Provider value={fakeIpc().ipc}>
      <PreferencesDialog key={next.id} preferences={next} submit={submit} sendAfterBody={() => {}} fontPx={14} spellCheck={false} />
    </IpcContext.Provider>
  );
  const view = render(show(dto));
  return { sent, redraw: (next: PreferencesDto) => view.rerender(show(next)), unmount: view.unmount };
}

/** Lets the window's queue of intents run. */
const settle = () => act(() => Promise.resolve());
const set = (change: unknown) => ({ type: 'Preferences', id: 2, action: { kind: 'set', change } });

describe('Preferences tabs', () => {
  afterEach(() => vi.useRealTimers());

  it('shows the tab bar with Rust’s words and asks Rust for another tab', async () => {
    const { sent } = draw(prefsOn('general', GENERAL));
    const bar = screen.getByRole('tablist');
    expect(within(bar).getAllByRole('tab').map((tab) => tab.textContent)).toEqual([
      'Allgemein',
      'Darstellung',
      'Datenschutz',
      'Konten',
    ]);
    expect(within(bar).getByRole('tab', { name: 'Allgemein' })).toHaveAttribute('aria-selected', 'true');
    fireEvent.click(within(bar).getByRole('tab', { name: 'Datenschutz' }));
    fireEvent.click(within(bar).getByRole('tab', { name: 'Allgemein' }));
    await settle();
    expect(sent).toEqual([{ type: 'Preferences', id: 2, action: { kind: 'show_tab', tab: 'privacy' } }]);
  });

  it('shows the Accounts list on its tab, and hides the tab bar under an account page', () => {
    const { redraw } = draw(prefsOn('accounts', []));
    expect(screen.getByRole('tablist')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Accounts' })).toBeInTheDocument();
    redraw({ ...prefsOn('accounts', []), page: accountPage() });
    expect(screen.queryByRole('tablist')).toBeNull();
  });

  it('draws each group with its “?” and sends a switch, a link and the help', async () => {
    const { sent } = draw(prefsOn('general', GENERAL));
    expect(screen.getByRole('heading', { name: 'Schreibtisch' })).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Hilfe' })).toHaveLength(2);
    fireEvent.click(screen.getByRole('switch', { name: 'In den Infobereich schließen' }));
    fireEvent.click(screen.getByRole('button', { name: /Nachrichtenregeln/ }));
    fireEvent.click(screen.getAllByRole('button', { name: 'Hilfe' })[1]!);
    await settle();
    expect(sent).toEqual([
      set({ key: 'close_to_tray', value: true }),
      { type: 'Rules', action: { kind: 'open', account: null } },
      { type: 'OpenHelp', topic: 'rules' },
    ]);
  });

  it('greys a row Rust says is not enabled', () => {
    draw(prefsOn('general', GENERAL));
    expect(screen.getByRole('switch', { name: 'Nach dem Kopieren aufräumen' })).toBeDisabled();
    expect(screen.getByRole('switch', { name: 'Bestätigungscodes anzeigen' })).toBeEnabled();
  });

  it('steps a number within Rust’s range and keeps a typed one on Enter, held in range', async () => {
    const { sent } = draw(prefsOn('general', GENERAL));
    fireEvent.click(screen.getByRole('button', { name: '+' }));
    const field = screen.getByRole('textbox', { name: 'Höchstzahl der Zeilen' });
    fireEvent.change(field, { target: { value: '9000' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    await settle();
    expect(sent).toEqual([set({ key: 'activity_log_limit', value: 510 }), set({ key: 'activity_log_limit', value: 2000 })]);
  });

  it('cannot step past the end of the range', () => {
    draw(prefsOn('appearance', APPEARANCE));
    expect(screen.getByRole('button', { name: '+' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '−' })).toBeEnabled();
  });

  it('sends the change Rust gave a toggle and a swatch', async () => {
    const { sent } = draw(prefsOn('appearance', APPEARANCE));
    expect(screen.getByRole('button', { name: 'System' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Dunkel' }));
    expect(screen.getByRole('radio', { name: 'Standard' })).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(screen.getByRole('radio', { name: 'Blaugrün' }));
    await settle();
    expect(sent).toEqual([set({ key: 'color_scheme', value: 'dark' }), set({ key: 'accent_color', value: 'teal' })]);
  });

  it('shows the choice Rust selected and sends the chosen one', async () => {
    const { sent } = draw(prefsOn('privacy', PRIVACY));
    const combo = screen.getByRole('button', { name: /Senden rückgängig machen/ });
    expect(combo).toHaveTextContent('10 Sekunden');
    fireEvent.click(combo);
    fireEvent.click(screen.getByRole('button', { name: '5 Sekunden' }));
    await settle();
    expect(sent).toEqual([set({ key: 'send_delay_seconds', value: 5 })]);
  });

  it('keeps a list 800 ms after the last key, without tidying the field while typed in', async () => {
    vi.useFakeTimers();
    const { sent } = draw(prefsOn('privacy', PRIVACY));
    const field = screen.getByLabelText('Riskante Endungen');
    fireEvent.change(field, { target: { value: 'exe, bat, ' } });
    act(() => vi.advanceTimersByTime(TEXT_SAVE_MS - 1));
    fireEvent.change(field, { target: { value: 'exe, bat, JS' } });
    act(() => vi.advanceTimersByTime(TEXT_SAVE_MS - 1));
    expect(sent).toEqual([]);
    act(() => vi.advanceTimersByTime(1));
    await settle();
    expect(sent).toEqual([set({ key: 'risky_attachment_extensions', value: 'exe, bat, JS' })]);
    expect(field).toHaveValue('exe, bat, JS');
  });

  it('keeps a list at once on Enter and then shows Rust’s tidy text', async () => {
    const { sent, redraw } = draw(prefsOn('privacy', PRIVACY));
    const field = screen.getByLabelText('Riskante Endungen');
    fireEvent.change(field, { target: { value: ' EXE,,bat ' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    await settle();
    expect(sent).toEqual([set({ key: 'risky_attachment_extensions', value: ' EXE,,bat ' })]);
    // Rust's answer: the same list, written tidy.
    redraw(prefsOn('privacy', PRIVACY));
    expect(field).toHaveValue('exe, bat');
  });

  it('keeps a list still waiting when the tab changes, without the window', async () => {
    const { sent, redraw } = draw(prefsOn('privacy', PRIVACY));
    fireEvent.change(screen.getByLabelText('Riskante Endungen'), { target: { value: 'exe, js' } });
    redraw(prefsOn('general', GENERAL));
    await settle();
    expect(sent).toEqual([{ type: 'SetSetting', change: { key: 'risky_attachment_extensions', value: 'exe, js' } }]);
  });

  it('unfolds the tracking rows, the address greyed while the pixel is off', () => {
    draw(prefsOn('privacy', PRIVACY));
    expect(screen.queryByRole('switch', { name: 'Zählpixel einfügen' })).toBeNull();
    const expander = screen.getByRole('button', { name: /Öffnungsverfolgung/ });
    expect(expander).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(expander);
    expect(screen.getByRole('switch', { name: 'Zählpixel einfügen' })).toBeEnabled();
    expect(screen.getByLabelText('Adresse des Zählpixels')).toBeDisabled();
  });
});
