// The composer's formatting toolbar, as GNOME's (`compose_toolbar.rs`): which
// buttons show for plain text, HTML and Markdown, and which are greyed out
// while the HTML source or the Markdown preview is shown. It only draws and
// reports what was pressed; the composer carries each action out.
import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useRef, useState } from 'react';

import type { BodyFormat } from '../bindings/BodyFormat';
import type { ComposeEdit } from '../bindings/ComposeEdit';
import type { ComposerToolDto } from '../bindings/ComposerToolDto';
import type { ComposerToolIcon } from '../bindings/ComposerToolIcon';
import type { SnippetDto } from '../bindings/SnippetDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';
import { TOOL_GLYPHS, type ToolGlyphName } from './toolGlyphs';

/** What a toolbar button asks the composer to do. */
export type ToolAction =
  | { kind: 'exec'; command: string; value?: string }
  | { kind: 'wrapTag'; tag: string }
  | { kind: 'lineSpacing'; multiplier: string }
  | { kind: 'markdown'; edit: ComposeEdit }
  | { kind: 'link' }
  | { kind: 'table' }
  | { kind: 'attach' }
  | { kind: 'image' }
  | { kind: 'source' }
  | { kind: 'preview' };

interface Props {
  format: BodyFormat;
  /** The HTML source is shown in place of the editor. */
  isSource: boolean;
  /** The Markdown preview is shown in place of the text. */
  isPreview: boolean;
  /** Plain text that looks like Markdown may be previewed too. */
  canPreview: boolean;
  /** The "Include signature" switch. */
  includeSignature: boolean;
  /** The snippets, in the order the menu lists them. */
  snippets: SnippetDto[];
  /** The menu has enough snippets to be worth a search box. */
  offersSnippetSearch: boolean;
  onAction(action: ToolAction): void;
  onFormat(format: BodyFormat): void;
  onToggleSignature(): void;
  onSnippet(id: string): void;
  /** "Manage snippets…": Preferences on the Composing tab. */
  onManageSnippets?(): void;
  /** Extensions' buttons, after "Attach files" as GNOME places them; none
   * draws nothing. */
  tools?: ComposerToolDto[];
  /** An extension's button was pressed, by its `tool`. */
  onTool?(tool: string): void;
  /** Shown at the end of the row, as GNOME shows the attached files. */
  children?: ReactNode;
}

/** The app's glyph for each icon an extension may ask for. */
const TOOL_ICON_GLYPHS: Record<ComposerToolIcon, ToolGlyphName> = {
  replace: 'replace',
  preview: 'preview',
};

const FORMATS: { format: BodyFormat; label: () => string }[] = [
  { format: 'plain', label: () => t('Plain text') },
  { format: 'html', label: () => 'HTML' },
  { format: 'markdown', label: () => t('Markdown') },
];

const HEADINGS: { tag: string; label: () => string }[] = [
  { tag: 'p', label: () => t('Paragraph') },
  { tag: 'h1', label: () => t('Heading 1') },
  { tag: 'h2', label: () => t('Heading 2') },
  { tag: 'h3', label: () => t('Heading 3') },
];

const SPACINGS: { multiplier: string; label: () => string }[] = [
  { multiplier: '1', label: () => t('Single') },
  { multiplier: '1.15', label: () => '1.15' },
  { multiplier: '1.5', label: () => '1.5' },
  { multiplier: '2', label: () => t('Double') },
];

/** A press on a tool must not take the keyboard (and the selection) out of
 * the body. */
const keepFocus = (event: MouseEvent) => event.preventDefault();

export function ToolGlyph({ name }: { name: ToolGlyphName }) {
  const glyph = TOOL_GLYPHS[name];
  return (
    <svg className={`icon tool-glyph tool-${glyph.tint}`} viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" fill="currentColor">
      {glyph.parts.map((part) => (
        <path
          key={part.d}
          d={part.d}
          opacity={'opacity' in part ? part.opacity : undefined}
          fillRule={'evenOdd' in part ? 'evenodd' : undefined}
        />
      ))}
    </svg>
  );
}

interface ToolProps {
  glyph: ToolGlyphName;
  label: string;
  title?: string;
  disabled?: boolean;
  pressed?: boolean;
  onPress?(): void;
}

export function Tool({ glyph, label, title = label, disabled = false, pressed, onPress }: ToolProps) {
  return (
    <button
      type="button"
      className="composer-button composer-tool"
      aria-label={label}
      title={title}
      aria-pressed={pressed}
      disabled={disabled || !onPress}
      onMouseDown={keepFocus}
      onClick={onPress}
    >
      <ToolGlyph name={glyph} />
    </button>
  );
}

/** A tool that opens a short list to choose from. The list takes the
 * keyboard when it opens, so Escape and a click elsewhere close it, even
 * when the caret was in the editor frame (whose keys the page never sees). */
function ToolMenu({ label, button, disabled, children }: { label: string; button: ReactNode; disabled: boolean; children(close: () => void): ReactNode }) {
  const [isOpen, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const items = () => Array.from(list.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
  useEffect(() => {
    if (isOpen) (list.current?.querySelector<HTMLElement>('[data-autofocus]') ?? items()[0])?.focus();
  }, [isOpen]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (!isOpen) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      setOpen(false);
      opener.current?.focus();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const all = items();
      const at = all.indexOf(document.activeElement as HTMLElement);
      all[(at + (event.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length]?.focus();
    }
  };
  return (
    <div className="composer-tool-menu" onKeyDown={onKeyDown} onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && setOpen(false)}>
      <button
        ref={opener}
        type="button"
        className="composer-button composer-tool"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={isOpen}
        disabled={disabled}
        onMouseDown={keepFocus}
        onClick={() => setOpen(!isOpen)}
      >
        {button}
      </button>
      {isOpen && (
        <ul ref={list} className="composer-choices composer-tool-choices" role="menu" aria-label={label}>
          {children(() => setOpen(false))}
        </ul>
      )}
    </div>
  );
}

function MenuItem({ label, onChoose }: { label: string; onChoose(): void }) {
  return (
    <li role="none">
      <button type="button" role="menuitem" onMouseDown={keepFocus} onClick={onChoose}>
        {label}
      </button>
    </li>
  );
}

/** The snippets to choose from; a search box narrows them when there are
 * many (GNOME's rule: Rust says when). */
function SnippetList({
  snippets,
  offersSearch,
  onChoose,
  onManage,
}: {
  snippets: SnippetDto[];
  offersSearch: boolean;
  onChoose(id: string): void;
  onManage?(): void;
}) {
  const [query, setQuery] = useState('');
  const needle = query.trim().toLowerCase();
  const shown = needle === '' ? snippets : snippets.filter((snippet) => snippet.name.toLowerCase().includes(needle));
  return (
    <>
      {offersSearch && (
        <li role="none">
          <input
            data-autofocus
            type="search"
            className="composer-tool-search"
            aria-label={t('Search snippets')}
            placeholder={t('Search snippets')}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </li>
      )}
      {shown.length === 0 && (
        <li role="none" className="composer-tool-empty">
          {t('No snippets yet')}
        </li>
      )}
      {shown.map((snippet) => (
        <MenuItem key={snippet.id} label={snippet.name} onChoose={() => onChoose(snippet.id)} />
      ))}
      {onManage && <MenuItem label={t('Manage snippets…')} onChoose={onManage} />}
    </>
  );
}

const Separator = () => <span className="composer-tool-separator" role="separator" />;

/**
 * GNOME's HTML formatting tools (`append_html_format_handles`): text styles,
 * blocks and spacing, then links, pictures, tables, rules, code and clearing.
 * The composer and the signature dialog show the same group.
 */
export function HtmlFormatTools({ isLocked, onAction }: { isLocked: boolean; onAction(action: ToolAction): void }) {
  const act = (action: ToolAction) => () => onAction(action);
  const exec = (command: string, value?: string) => act({ kind: 'exec', command, value });
  return (
    <>
      <Tool glyph="bold" label={t('Bold (Ctrl+B)')} disabled={isLocked} onPress={exec('bold')} />
      <Tool glyph="italic" label={t('Italic (Ctrl+I)')} disabled={isLocked} onPress={exec('italic')} />
      <Tool glyph="underline" label={t('Underline (Ctrl+U)')} disabled={isLocked} onPress={exec('underline')} />
      <Tool glyph="strikethrough" label={t('Strikethrough')} disabled={isLocked} onPress={exec('strikethrough')} />
      <Separator />
      <Tool glyph="listBullet" label={t('Bulleted list (Ctrl+Shift+8)')} disabled={isLocked} onPress={exec('insertUnorderedList')} />
      <Tool glyph="listNumber" label={t('Numbered list (Ctrl+Shift+7)')} disabled={isLocked} onPress={exec('insertOrderedList')} />
      <Tool glyph="quote" label={t('Quote (Ctrl+Shift+9)')} disabled={isLocked} onPress={exec('formatBlock', 'blockquote')} />
      <ToolMenu label={t('Heading')} button={<ToolGlyph name="heading" />} disabled={isLocked}>
        {(close) =>
          HEADINGS.map(({ tag, label }) => (
            <MenuItem
              key={tag}
              label={label()}
              onChoose={() => {
                close();
                onAction({ kind: 'exec', command: 'formatBlock', value: tag });
              }}
            />
          ))
        }
      </ToolMenu>
      <ToolMenu
        label={t('Line spacing')}
        button={
          <>
            1.5
            <Icon name="chevronDown" />
          </>
        }
        disabled={isLocked}
      >
        {(close) =>
          SPACINGS.map(({ multiplier, label }) => (
            <MenuItem
              key={multiplier}
              label={label()}
              onChoose={() => {
                close();
                onAction({ kind: 'lineSpacing', multiplier });
              }}
            />
          ))
        }
      </ToolMenu>
      <Separator />
      <Tool glyph="link" label={t('Insert link (Ctrl+K)')} disabled={isLocked} onPress={act({ kind: 'link' })} />
      <Tool glyph="image" label={t('Insert image')} disabled={isLocked} onPress={act({ kind: 'image' })} />
      <Tool glyph="table" label={t('Insert table')} disabled={isLocked} onPress={act({ kind: 'table' })} />
      <Tool glyph="rule" label={t('Horizontal rule')} disabled={isLocked} onPress={exec('insertHorizontalRule')} />
      <Tool glyph="code" label={t('Inline code')} disabled={isLocked} onPress={act({ kind: 'wrapTag', tag: 'code' })} />
      <Tool glyph="clear" label={t('Clear formatting')} disabled={isLocked} onPress={exec('removeFormat')} />
    </>
  );
}

// eslint-disable-next-line max-lines-per-function
export function ComposeToolbar({
  format,
  isSource,
  isPreview,
  canPreview,
  includeSignature,
  snippets,
  offersSnippetSearch,
  onAction,
  onFormat,
  onToggleSignature,
  onSnippet,
  onManageSnippets,
  tools = [],
  onTool,
  children,
}: Props) {
  const isHtml = format === 'html';
  const isMarkdown = format === 'markdown';
  // GNOME greys the formatting out while the source or the preview is shown.
  const isLocked = isSource || isPreview;
  const act = (action: ToolAction) => () => onAction(action);
  const markdown = (edit: ComposeEdit) => act({ kind: 'markdown', edit });
  const unlessLocked = (press: () => void) => (isLocked ? undefined : press);

  return (
    <div className="composer-tools" role="toolbar" aria-label={t('Formatting toolbar')}>
      {isHtml && <HtmlFormatTools isLocked={isLocked} onAction={onAction} />}
      {isMarkdown && (
        <>
          <Tool glyph="bold" label={t('Bold (Ctrl+B)')} onPress={unlessLocked(markdown({ kind: 'bold' }))} />
          <Tool glyph="italic" label={t('Italic (Ctrl+I)')} onPress={unlessLocked(markdown({ kind: 'italic' }))} />
          {/* Markdown has no underline; GNOME shows the button there and it does nothing. */}
          <Tool glyph="underline" label={t('Underline (Ctrl+U)')} />
          <Tool glyph="strikethrough" label={t('Strikethrough')} onPress={unlessLocked(markdown({ kind: 'strikethrough' }))} />
          <Separator />
          <Tool glyph="link" label={t('Insert link (Ctrl+K)')} disabled={isLocked} onPress={act({ kind: 'link' })} />
          <Tool glyph="image" label={t('Insert image')} disabled={isLocked} onPress={act({ kind: 'image' })} />
        </>
      )}
      <Tool glyph="attach" label={t('Attach files')} onPress={act({ kind: 'attach' })} />
      {tools.length > 0 && <Separator />}
      {tools.map((tool) => (
        <Tool
          key={tool.tool}
          glyph={TOOL_ICON_GLYPHS[tool.icon]}
          label={tool.label}
          onPress={onTool && (() => onTool(tool.tool))}
        />
      ))}
      <Separator />
      <Tool glyph="signature" label={t('Include signature')} disabled={isLocked} pressed={includeSignature} onPress={onToggleSignature} />
      <ToolMenu label={t('Insert snippet')} button={<ToolGlyph name="snippets" />} disabled={isLocked}>
        {(close) => (
          <SnippetList
            snippets={snippets}
            offersSearch={offersSnippetSearch}
            onChoose={(id) => {
              close();
              onSnippet(id);
            }}
            onManage={
              onManageSnippets &&
              (() => {
                close();
                onManageSnippets();
              })
            }
          />
        )}
      </ToolMenu>
      {isMarkdown && (
        <>
          <Tool glyph="quote" label={t('Quote')} disabled={isLocked} onPress={markdown({ kind: 'quote' })} />
          <Tool glyph="listBullet" label={t('Bulleted list')} disabled={isLocked} onPress={markdown({ kind: 'bullet_list' })} />
          <Tool glyph="listNumber" label={t('Numbered list')} disabled={isLocked} onPress={markdown({ kind: 'numbered_list' })} />
          <Tool glyph="code" label={t('Inline code')} disabled={isLocked} onPress={markdown({ kind: 'code' })} />
        </>
      )}
      {isHtml && (
        <Tool glyph="source" label={t('HTML source (Ctrl+Shift+H)')} pressed={isSource} onPress={act({ kind: 'source' })} />
      )}
      {(isMarkdown || canPreview) && (
        <Tool
          glyph="preview"
          label={t('Preview (Ctrl+Shift+P)')}
          title={
            isMarkdown
              ? t('Preview (Ctrl+Shift+P)')
              : t('Preview only. Switch the format dropdown to Markdown to send a formatted message.')
          }
          pressed={isPreview}
          onPress={act({ kind: 'preview' })}
        />
      )}
      <label className="composer-format">
        <select aria-label={t('Message format')} title={t('Message format')} value={format} onChange={(event) => onFormat(event.target.value as BodyFormat)}>
          {FORMATS.map(({ format: value, label }) => (
            <option key={value} value={value}>
              {label()}
            </option>
          ))}
        </select>
        <Icon name="chevronDown" />
      </label>
      {children}
    </div>
  );
}
