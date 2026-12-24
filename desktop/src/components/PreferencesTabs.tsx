// The Preferences tabs other than Accounts: GNOME's tab bar, and the groups
// and rows Rust lists for the shown tab. Each row id has one control in
// ROW_CONTROLS (tsc fails if a row has none); a control sends the typed
// setting change, and Rust checks it, keeps it and draws the row again.
import { type ReactNode, useEffect, useRef, useState } from 'react';

import type { ExtensionTabDto } from '../bindings/ExtensionTabDto';
import type { HelpTopic } from '../bindings/HelpTopic';
import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import type { PreferencesGroupDto } from '../bindings/PreferencesGroupDto';
import type { PreferencesRowDto } from '../bindings/PreferencesRowDto';
import type { PreferencesRowId } from '../bindings/PreferencesRowId';
import type { PreferencesTab } from '../bindings/PreferencesTab';
import type { PreferencesTabDto } from '../bindings/PreferencesTabDto';
import type { RowControlDto } from '../bindings/RowControlDto';
import type { SettingChange } from '../bindings/SettingChange';
import { HelpButton } from './HelpButton';
import { hasIcon, Icon, type IconName } from './Icon';
import { ChoiceRow, EntryRow, SwitchRow } from './rows';
import { SnippetsGroup } from './SnippetsGroup';
import './PreferencesTabs.css';

type Send = (intent: Intent) => Promise<void>;

/** How long a list row waits after the last key before it is kept (GNOME's
 * `CSV_SAVE_DELAY`). */
export const TEXT_SAVE_MS = 800;

const TAB_ICONS: Record<PreferencesTab, IconName> = {
  general: 'tools',
  appearance: 'appearance',
  composing: 'edit',
  privacy: 'lock',
  accounts: 'person',
  contacts: 'addressBook',
  keyboard: 'keyboard',
};

/** What a row's control is, and what it sends. */
type RowControl =
  | { kind: 'switch'; change(on: boolean): SettingChange }
  | { kind: 'number'; change(value: number): SettingChange }
  | { kind: 'text'; change(text: string): SettingChange }
  | { kind: 'link'; icon: IconName; intent: Intent }
  // These send the change Rust gave each choice.
  | { kind: 'choice' }
  | { kind: 'toggles' }
  | { kind: 'swatches' }
  | { kind: 'expander' };

const ROW_CONTROLS: Record<PreferencesRowId, RowControl> = {
  close_to_tray: { kind: 'switch', change: (value) => ({ key: 'close_to_tray', value }) },
  message_list_mode: { kind: 'choice' },
  show_message_preview: { kind: 'switch', change: (value) => ({ key: 'show_message_preview', value }) },
  list_density: { kind: 'choice' },
  mark_trash_read: { kind: 'switch', change: (value) => ({ key: 'mark_trash_read', value }) },
  folder_pane_accounts: { kind: 'choice' },
  show_verification_codes: { kind: 'switch', change: (value) => ({ key: 'show_verification_codes', value }) },
  cleanup_verification_codes: { kind: 'switch', change: (value) => ({ key: 'cleanup_verification_codes', value }) },
  message_rules: { kind: 'link', icon: 'rules', intent: { type: 'Rules', action: { kind: 'open', account: null } } },
  activity_log_limit: { kind: 'number', change: (value) => ({ key: 'activity_log_limit', value }) },
  color_scheme: { kind: 'toggles' },
  accent_color: { kind: 'swatches' },
  application_font_size: { kind: 'number', change: (value) => ({ key: 'application_font_size', value }) },
  reader_font_size: { kind: 'number', change: (value) => ({ key: 'reader_font_size', value }) },
  editor_font_size: { kind: 'number', change: (value) => ({ key: 'editor_font_size', value }) },
  compose_format: { kind: 'choice' },
  send_delay: { kind: 'choice' },
  typical_inline_images: { kind: 'text', change: (value) => ({ key: 'typical_inline_image_extensions', value }) },
  load_remote_images: { kind: 'switch', change: (value) => ({ key: 'load_remote_images', value }) },
  risky_extensions: { kind: 'text', change: (value) => ({ key: 'risky_attachment_extensions', value }) },
  risky_mime_types: { kind: 'text', change: (value) => ({ key: 'risky_attachment_mime_types', value }) },
  request_mdn: { kind: 'switch', change: (value) => ({ key: 'request_mdn', value }) },
  open_tracking: { kind: 'expander' },
  insert_tracking_pixel: { kind: 'switch', change: (value) => ({ key: 'insert_tracking_pixel', value }) },
  tracking_pixel_url: { kind: 'text', change: (value) => ({ key: 'tracking_pixel_url', value }) },
  open_contacts: { kind: 'link', icon: 'addressBook', intent: { type: 'Contacts', action: { kind: 'open' } } },
  collect_outgoing_contacts: { kind: 'switch', change: (value) => ({ key: 'collect_outgoing_contacts', value }) },
};

/** GNOME's narrow view switcher bar: the tabs at the window's foot. */
export function PreferencesTabBar({
  tabs,
  current,
  onShow,
  extensionTabs = [],
  currentExtension = null,
  onShowExtension,
}: {
  tabs: PreferencesTabDto[];
  current: PreferencesTab;
  onShow(tab: PreferencesTab): void;
  /** The tabs extensions add, after the built-in ones. */
  extensionTabs?: ExtensionTabDto[];
  /** The id of the extension tab shown instead of `current`, if any. */
  currentExtension?: string | null;
  onShowExtension?(id: string): void;
}) {
  return (
    <nav className="prefs-tabs" role="tablist">
      {tabs.map(({ tab, label }) => (
        <button
          key={tab}
          type="button"
          role="tab"
          className="prefs-tab"
          aria-selected={currentExtension === null && tab === current}
          onClick={() => (currentExtension !== null || tab !== current) && onShow(tab)}
        >
          <Icon name={TAB_ICONS[tab]} />
          <span>{label}</span>
        </button>
      ))}
      {extensionTabs.map(({ id, title, icon }) => (
        <button
          key={id}
          type="button"
          role="tab"
          className="prefs-tab"
          aria-selected={id === currentExtension}
          onClick={() => id !== currentExtension && onShowExtension?.(id)}
        >
          <Icon name={hasIcon(icon) ? icon : 'settings'} />
          <span>{title}</span>
        </button>
      ))}
    </nav>
  );
}

/** The "?" on a group's header: its help section. */
export function GroupHelp({ topic, label, send }: { topic: HelpTopic; label: string; send(intent: Intent): unknown }) {
  return <HelpButton topic={topic} label={label} className="prefs-group-help" send={send} />;
}

/** The shown tab's groups; `children` are drawn after them. */
export function PreferencesGroups({ preferences, send, children }: { preferences: PreferencesDto; send: Send; children?: ReactNode }) {
  const { id, groups, labels } = preferences;
  const change = (change: SettingChange) => send({ type: 'Preferences', id, action: { kind: 'set', change } });
  return (
    <div className="prefs-page">
      {groups.map((group) => (
        <Group key={group.title} group={group} helpLabel={labels.help} send={send} change={change} />
      ))}
      {preferences.snippets && (
        <SnippetsGroup
          group={preferences.snippets}
          window={id}
          send={send}
          help={<GroupHelp topic={preferences.snippets.help} label={labels.help} send={send} />}
        />
      )}
      {children}
    </div>
  );
}

function Group({
  group,
  helpLabel,
  send,
  change,
}: {
  group: PreferencesGroupDto;
  helpLabel: string;
  send: Send;
  change(change: SettingChange): Promise<void>;
}) {
  return (
    <section className="prefs-group">
      <div className="prefs-group-header">
        <h3 className="prefs-group-title">{group.title}</h3>
        {group.help && <GroupHelp topic={group.help} label={helpLabel} send={send} />}
      </div>
      {group.description && <p className="prefs-group-detail">{group.description}</p>}
      <div className="boxed-list">
        {group.rows.map((row) => (
          <Row key={row.id} row={row} send={send} change={change} />
        ))}
      </div>
    </section>
  );
}

// eslint-disable-next-line max-lines-per-function
function Row({ row, send, change }: { row: PreferencesRowDto; send: Send; change(change: SettingChange): Promise<void> }) {
  const control = ROW_CONTROLS[row.id];
  const shown = row.control;
  const subtitle = row.subtitle ?? '';
  if (control.kind !== shown.kind) {
    console.error('preferences: the row is drawn with another control', row.id);
    return null;
  }
  switch (shown.kind) {
    case 'switch':
      return (
        control.kind === 'switch' && (
          <SwitchRow
            title={row.title}
            detail={subtitle}
            on={shown.on}
            disabled={!row.enabled}
            onToggle={(on) => void change(control.change(on))}
          />
        )
      );
    case 'choice':
      return (
        <ChoiceRow
          title={row.title}
          detail={row.subtitle ?? undefined}
          value={String(shown.selected)}
          options={shown.options.map((option, at) => ({ value: String(at), label: option.label }))}
          onChoose={(at) => {
            const chosen = shown.options[Number(at)];
            if (chosen) void change(chosen.change);
          }}
        />
      );
    case 'toggles':
      return (
        <div className="plain-row">
          <RowText title={row.title} subtitle={row.subtitle} />
          <div className="prefs-toggles" role="group" aria-label={row.title}>
            {shown.options.map((option, at) => (
              <button
                key={option.label}
                type="button"
                aria-pressed={at === shown.selected}
                onClick={() => at !== shown.selected && void change(option.change)}
              >
                {option.label}
              </button>
            ))}
          </div>
        </div>
      );
    case 'swatches':
      return (
        <div className="prefs-swatches" role="radiogroup" aria-label={row.title}>
          {shown.swatches.map((swatch, at) => (
            <button
              key={swatch.label}
              type="button"
              role="radio"
              className={'prefs-swatch' + (swatch.is_default ? ' default' : '')}
              aria-checked={at === shown.selected}
              aria-label={swatch.label}
              title={swatch.tooltip}
              onClick={() => at !== shown.selected && void change(swatch.change)}
            >
              <span style={swatch.is_default ? undefined : { background: swatch.color }}>
                {swatch.is_default && <Icon name="settings" />}
              </span>
            </button>
          ))}
        </div>
      );
    case 'number':
      return control.kind === 'number' && <NumberRow row={row} shown={shown} send={(n) => void change(control.change(n))} />;
    case 'text':
      return (
        control.kind === 'text' && (
          <TextRow
            row={row}
            text={shown.text}
            send={(text) => change(control.change(text))}
            flush={(text) => void send({ type: 'SetSetting', change: control.change(text) })}
          />
        )
      );
    case 'link':
      return (
        control.kind === 'link' && (
          <button type="button" className="action-row" onClick={() => void send(control.intent)}>
            <Icon name={control.icon} />
            <RowText title={row.title} subtitle={row.subtitle} />
            <Icon name="chevronRight" />
          </button>
        )
      );
    case 'expander':
      return <ExpanderRow row={row} rows={shown.rows} send={send} change={change} />;
    default: {
      const unknown: never = shown;
      return unknown;
    }
  }
}

function RowText({ title, subtitle }: { title: string; subtitle: string | null }) {
  return (
    <span className="row-text">
      <span className="row-title">{title}</span>
      {subtitle && <span className="row-detail">{subtitle}</span>}
    </span>
  );
}

/** GNOME's spin row: − and + step, a typed number is kept on Enter or on
 * leaving the field, held within the row's range as a spin button holds it. */
function NumberRow({
  row,
  shown,
  send,
}: {
  row: PreferencesRowDto;
  shown: Extract<RowControlDto, { kind: 'number' }>;
  send(value: number): void;
}) {
  const { value, min, max, step } = shown;
  const [typed, setTyped] = useState<string | null>(null);
  const keep = (next: number) => {
    const held = Math.min(max, Math.max(min, next));
    if (held !== value) send(held);
  };
  const commit = () => {
    if (typed === null) return;
    const number = Number.parseInt(typed, 10);
    setTyped(null);
    if (Number.isFinite(number)) keep(number);
  };
  return (
    <div className="spin-row prefs-spin-row">
      <label>
        <RowText title={row.title} subtitle={row.subtitle} />
        <input
          type="text"
          inputMode="numeric"
          value={typed ?? String(value)}
          aria-label={row.title}
          onChange={(event) => setTyped(event.target.value.replace(/[^0-9]/g, ''))}
          onKeyDown={(event) => event.key === 'Enter' && commit()}
          onBlur={commit}
        />
      </label>
      <button type="button" className="row-button prefs-step" aria-label="−" disabled={value <= min} onClick={() => keep(value - step)}>
        <Icon name="minus" />
      </button>
      <button type="button" className="row-button prefs-step" aria-label="+" disabled={value >= max} onClick={() => keep(value + step)}>
        <Icon name="add" />
      </button>
    </div>
  );
}

/** GNOME's entry row bound to a setting: kept TEXT_SAVE_MS after the last
 * key, on Enter, or on leaving the field. While the field is being typed in
 * it keeps the typed text; on Enter or leaving it shows Rust's tidy text.
 * Text still waiting when the row goes (another tab, the window closed) is
 * kept with `flush`, which needs no open window. */
function TextRow({
  row,
  text,
  send,
  flush,
}: {
  row: PreferencesRowDto;
  text: string;
  send(text: string): Promise<void>;
  flush(text: string): void;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const timer = useRef<number | null>(null);
  const pending = useRef<string | null>(null);
  const sendRef = useRef(send);
  const flushRef = useRef(flush);
  useEffect(() => {
    sendRef.current = send;
    flushRef.current = flush;
  });
  const stopTimer = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };
  // A tab change or the window closing keeps what was typed last.
  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
      if (pending.current !== null) flushRef.current(pending.current);
    },
    [],
  );
  const type = (next: string) => {
    setTyped(next);
    pending.current = next;
    stopTimer();
    timer.current = window.setTimeout(() => {
      timer.current = null;
      pending.current = null;
      void sendRef.current(next);
    }, TEXT_SAVE_MS);
  };
  const commit = () => {
    if (typed === null) return;
    stopTimer();
    pending.current = null;
    void send(typed).then(() => setTyped(null));
  };
  return (
    <EntryRow
      title={row.title}
      value={typed ?? text}
      disabled={!row.enabled}
      tooltip={row.tooltip ?? undefined}
      onChange={type}
      onCommit={commit}
    />
  );
}

/** GNOME's expander row: its own rows unfold under it. Folded at first, as
 * GNOME builds it. */
function ExpanderRow({
  row,
  rows,
  send,
  change,
}: {
  row: PreferencesRowDto;
  rows: PreferencesRowDto[];
  send: Send;
  change(change: SettingChange): Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  return (
    <div className="prefs-expander">
      <button type="button" className="expander-row" aria-expanded={open} onClick={() => setOpen(!open)}>
        <RowText title={row.title} subtitle={row.subtitle} />
        <Icon name={open ? 'chevronUp' : 'chevronDown'} />
      </button>
      {open && (
        <div className="prefs-expander-rows">
          {rows.map((inner) => (
            <Row key={inner.id} row={inner} send={send} change={change} />
          ))}
        </div>
      )}
    </div>
  );
}
