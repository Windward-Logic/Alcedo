// The composer's body and its toolbar: the shared HTML editor, or a text box
// for plain text and Markdown; GNOME's HTML source view and Markdown preview;
// and the toolbar's actions. Rust converts between formats, makes the HTML
// source safe and renders the preview; this screen holds what is typed.
import { type ClipboardEvent, type KeyboardEvent, type MutableRefObject, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import type { BodyFormat } from '../bindings/BodyFormat';
import type { ComposeEdit } from '../bindings/ComposeEdit';
import type { ComposerDto } from '../bindings/ComposerDto';
import type { Intent } from '../bindings/Intent';
import { type EditorKey, frameOrigin } from '../editor/editorChannel';
import { imagesAsHtml, imagesAsMarkdown, toHeld, toServed } from '../editor/inlineImages';
import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import { AttachmentChips } from './AttachmentChips';
import { ComposeToolbar, type ToolAction } from './ComposeToolbar';
import { EditorHost, type EditorHandle } from './EditorHost';
import { LinkDialog, TableDialog, type TableShape } from './InsertDialogs';
import { MAIL_FRAME_SANDBOX } from './Reader';

/** What the body area needs from the composer around it. */
export interface BodyChannel {
  /** The body as typed (HTML for an HTML message). */
  body: string;
  type(text: string): void;
  /** Send what is typed now. */
  flush(): void;
  /** The body as typed, with nothing left waiting to be sent. */
  takeBody(): string;
  send(intent: Intent): void;
  /** "Manage snippets…": Rust shows Preferences in the main window and brings
   * it forward, so a message's own window offers it too. */
  manageSnippets?(): void;
  /** Escape pressed in the editor frame. */
  onEscape(): void;
  /** Ctrl+Enter pressed in the editor frame. */
  onSend(): void;
  /** An extension's toolbar button (`ext:<extension>:<tool>`) was pressed. */
  runTool?(tool: string): void;
  /** Ctrl+Shift with a tool's letter, pressed in the editor frame. */
  onToolKey?(letter: string): void;
  /** Filled in with a way to leave the HTML source view, sending what it
   * holds, before a tool reads the body. */
  leaveSourceRef?: MutableRefObject<(() => void) | null>;
}

interface Props {
  composer: ComposerDto;
  fontPx: number;
  spellCheck: boolean;
  channel: BodyChannel;
}

type Dialog = { kind: 'link'; range: [number, number] | null } | { kind: 'table' } | null;

/** The part of `area` that is selected, or `null` when nothing is. */
function selectionOf(area: HTMLTextAreaElement | null): [number, number] | null {
  if (!area || area.selectionStart === area.selectionEnd) return null;
  return [area.selectionStart, area.selectionEnd];
}

/** Put `text` in place of `range` in `area`, as one undo step where the
 * browser can; else through `type`. */
function replaceRange(area: HTMLTextAreaElement, [start, end]: [number, number], text: string, type: (value: string) => void) {
  area.focus();
  area.setSelectionRange(start, end);
  const isInserted = typeof document.execCommand === 'function' && document.execCommand('insertText', false, text);
  if (!isInserted) type(area.value.slice(0, start) + text + area.value.slice(end));
}

/** The first picture on the clipboard, or `null`. */
function pastedPicture(clipboard: DataTransfer | null): File | null {
  return Array.from(clipboard?.files ?? []).find((file) => file.type.startsWith('image/')) ?? null;
}

// eslint-disable-next-line max-lines-per-function
export function ComposerBody({ composer, fontPx, spellCheck, channel }: Props) {
  const ipc = useIpc();
  const { id, format, body_revision: bodyRevision } = composer;
  const { body, type, flush, takeBody, send, manageSnippets } = channel;
  const editor = useRef<EditorHandle>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  const isEditorReady = useRef(false);
  /** What the editor was last given, so its echo is not taken for typing. */
  const loaded = useRef<string | null>(null);
  const [source, setSource] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Dialog>(null);
  const isHtml = format === 'html';
  const isSource = isHtml && source !== null;
  const isPreview = composer.preview_url !== null;
  /** The HTML source and the preview have no caret to put a picture at, so a
   * picture dropped there is attached. */
  const takesPictures = !isSource && !isPreview;
  /** The editor frame may show pictures from this origin only. */
  const mailOrigin = frameOrigin(composer.editor_url);

  const loadEditor = (html: string, focusAtStart = false) => {
    loaded.current = html;
    editor.current?.setHtml(toServed(html, mailOrigin), focusAtStart);
  };
  // A body Rust rewrote (another format, the HTML source made safe) goes
  // into the editor.
  useEffect(() => {
    if (isEditorReady.current) loadEditor(composer.body);
    // Only a new revision means a new body; `composer.body` alone is an echo.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bodyRevision]);
  useEffect(() => {
    if (!isHtml) isEditorReady.current = false;
  }, [isHtml]);

  // A reply puts the keyboard at the start of the body, once, as it opens.
  const isFirstLoad = useRef(true);
  const onEditorReady = () => {
    isEditorReady.current = true;
    loadEditor(body, isFirstLoad.current && composer.focus === 'body');
    isFirstLoad.current = false;
  };
  useEffect(() => {
    const area = text.current;
    if (composer.focus !== 'body' || isHtml || !area) return;
    area.focus();
    area.setSelectionRange(0, 0);
    // Only a new request for the keyboard asks.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [composer.focus_request]);
  const onEditorHtml = (shown: string) => {
    // Rust is given the pictures as it names them, not by the page's address.
    const html = toHeld(shown, mailOrigin);
    if (html === loaded.current) return;
    loaded.current = null;
    type(html);
  };

  // Pictures Rust has for the body go in at the caret, once for each request.
  const insertedRequest = useRef(`${id}:${composer.inline_request}`);
  useEffect(() => {
    const request = `${id}:${composer.inline_request}`;
    if (request === insertedRequest.current) return;
    insertedRequest.current = request;
    if (composer.inline_images.length === 0) return;
    if (isHtml) {
      editor.current?.insertHTML(imagesAsHtml(composer.inline_images, mailOrigin));
      editor.current?.focus();
    } else if (text.current) {
      const area = text.current;
      replaceRange(area, [area.selectionStart, area.selectionEnd], imagesAsMarkdown(composer.inline_images), type);
    }
    // Only a new request inserts; the other values are read as they are then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, composer.inline_request]);

  /** A picture pasted from the clipboard goes to Rust, as raw bytes, unless it
   * is over the limit, which Rust only has to hear about. */
  const pasteImage = async (image: Blob) => {
    if (image.size > composer.max_pasted_image_bytes) return send({ type: 'PastedImageTooLarge', id });
    const bytes = new Uint8Array(await image.arrayBuffer());
    await ipc.attachPasted(id, bytes).catch((error: unknown) => console.debug('paste refused', error));
  };
  const onTextPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const image = pastedPicture(event.clipboardData);
    if (!image) return;
    event.preventDefault();
    void pasteImage(image);
  };

  // A snippet Rust has the text of goes in at the caret, once for each
  // request: HTML into the editor, text into the box.
  const insertedSnippet = useRef(`${id}:${composer.snippet_request}`);
  useEffect(() => {
    const request = `${id}:${composer.snippet_request}`;
    if (request === insertedSnippet.current) return;
    insertedSnippet.current = request;
    if (isHtml) {
      editor.current?.insertHTML(composer.snippet_text);
      editor.current?.focus();
    } else if (text.current) {
      const area = text.current;
      replaceRange(area, [area.selectionStart, area.selectionEnd], composer.snippet_text, type);
    }
    // Only a new request inserts; the other values are read as they are then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, composer.snippet_request]);

  // The body as typed goes first, so Rust changes the signature of what is
  // on screen.
  const toggleSignature = () => {
    flush();
    send({ type: 'ComposerSignature', id, include: !composer.include_signature });
  };

  const showSource = (shown: boolean) => {
    if (shown) {
      flush();
      // The source view replaces the frame; a new one loads when it is left.
      isEditorReady.current = false;
      setSource(body);
      return;
    }
    if (source !== null) send({ type: 'ComposerHtmlSource', id, html: source });
    setSource(null);
  };
  // A tool reads what the source view holds, as a format switch does.
  const { leaveSourceRef } = channel;
  useEffect(() => {
    if (!leaveSourceRef) return;
    leaveSourceRef.current = () => {
      if (source !== null) showSource(false);
    };
    return () => {
      leaveSourceRef.current = null;
    };
  });
  const toolLetters = composer.tools.flatMap((tool) => (tool.shortcut ? [tool.shortcut.key] : [])).join('');

  const togglePreview = () => {
    flush();
    send({ type: 'ComposerPreview', id, shown: !isPreview });
  };
  const chooseFormat = (next: BodyFormat) => {
    // GNOME leaves the source view first, so what was written there counts.
    const written = source ?? takeBody();
    if (source !== null) send({ type: 'ComposerHtmlSource', id, html: source });
    setSource(null);
    send({ type: 'ComposerFormat', id, format: next, body: written });
  };

  /** A Markdown edit on the selected text; GNOME does nothing without one. */
  const editMarkdown = async (edit: ComposeEdit, range = selectionOf(text.current)) => {
    const area = text.current;
    if (!area || !range) return;
    const selected = area.value.slice(range[0], range[1]);
    const replacement = await ipc.composeEdit(edit, selected).catch(() => null);
    // The text may have changed while Rust answered.
    if (replacement === null || area.value.slice(range[0], range[1]) !== selected) return;
    replaceRange(area, range, replacement, type);
  };
  const insertTable = async ({ rows, columns, header }: TableShape) => {
    const html = await ipc.composeEdit({ kind: 'html_table', rows, columns, header }, '').catch(() => null);
    if (html !== null) editor.current?.insertHTML(html);
  };

  const act = (action: ToolAction) => {
    const html = editor.current;
    switch (action.kind) {
      case 'exec':
        html?.exec(action.command, action.value ?? null);
        return html?.focus();
      case 'wrapTag':
        html?.wrapTag(action.tag);
        return html?.focus();
      case 'lineSpacing':
        html?.applyLineSpacing(action.multiplier);
        return html?.focus();
      case 'markdown':
        return void editMarkdown(action.edit);
      case 'link':
        return setDialog({ kind: 'link', range: selectionOf(text.current) });
      case 'table':
        return setDialog({ kind: 'table' });
      case 'attach':
        return send({ type: 'AttachFiles', id });
      case 'image':
        return send({ type: 'InsertImages', id });
      case 'source':
        return showSource(!isSource);
      case 'preview':
        return togglePreview();
    }
  };

  const answerLink = (url: string | null) => {
    const asked = dialog;
    setDialog(null);
    if (url === null || asked?.kind !== 'link') return;
    if (isHtml) {
      editor.current?.exec('createLink', url);
      editor.current?.focus();
    } else {
      void editMarkdown({ kind: 'link', url }, asked.range);
    }
  };
  const answerTable = (shape: TableShape | null) => {
    setDialog(null);
    if (shape) void insertTable(shape);
  };

  const onEditorKey = (key: EditorKey) => {
    if (key === 'escape') channel.onEscape();
    else if (key === 'send') channel.onSend();
    else if (key === 'link') act({ kind: 'link' });
    else showSource(true);
  };

  // GNOME's keys while the keyboard is in a text box; the HTML editor's
  // come from its frame.
  const onKeyDown = (event: KeyboardEvent) => {
    if (!event.ctrlKey || event.altKey || event.metaKey) return;
    const key = event.key.toLowerCase();
    const run = (action: ToolAction | null) => {
      event.preventDefault();
      if (action) act(action);
    };
    if (event.shiftKey) {
      if (key === 'p' && composer.can_preview) run({ kind: 'preview' });
      else if (key === 'h' && isSource) run({ kind: 'source' });
      return;
    }
    if (format !== 'markdown') return;
    if (key === 'b') run({ kind: 'markdown', edit: { kind: 'bold' } });
    else if (key === 'i') run({ kind: 'markdown', edit: { kind: 'italic' } });
    else if (key === 'u') run(null);
    else if (key === 'k') run({ kind: 'link' });
  };

  let area;
  if (isPreview) {
    area = (
      <iframe
        key={composer.preview_url}
        className="composer-preview"
        title={t('Preview')}
        src={composer.preview_url ?? undefined}
        sandbox={MAIL_FRAME_SANDBOX}
        referrerPolicy="no-referrer"
      />
    );
  } else if (isSource) {
    area = (
      <textarea
        className="composer-body composer-source"
        aria-label={t('HTML source')}
        spellCheck={false}
        style={{ fontSize: fontPx }}
        value={source ?? ''}
        onChange={(event) => setSource(event.target.value)}
      />
    );
  } else if (isHtml) {
    area = (
      <EditorHost
        ref={editor}
        src={composer.editor_url}
        fontPx={fontPx}
        spellCheck={spellCheck}
        onReady={onEditorReady}
        onHtml={onEditorHtml}
        onKey={onEditorKey}
        onImage={(image) => void pasteImage(image)}
        toolLetters={toolLetters}
        onToolKey={channel.onToolKey}
      />
    );
  } else {
    area = (
      <textarea
        ref={text}
        className="composer-body"
        aria-label={t('Message body')}
        spellCheck={spellCheck}
        style={{ fontSize: fontPx }}
        value={body}
        onChange={(event) => type(event.target.value)}
        onPaste={onTextPaste}
        onBlur={flush}
      />
    );
  }

  return (
    <>
      <ComposeToolbar
        format={format}
        isSource={isSource}
        isPreview={isPreview}
        canPreview={composer.can_preview}
        includeSignature={composer.include_signature}
        snippets={composer.snippets}
        offersSnippetSearch={composer.offers_snippet_search}
        onAction={act}
        onFormat={chooseFormat}
        onToggleSignature={toggleSignature}
        onSnippet={(snippet) => send({ type: 'InsertSnippet', id, snippet })}
        onManageSnippets={manageSnippets}
        tools={composer.tools}
        onTool={channel.runTool}
      >
        <AttachmentChips
          attachments={composer.attachments}
          onRemove={(attachment) => send({ type: 'RemoveAttachment', id, attachment })}
        />
      </ComposeToolbar>
      <div className="composer-body-area" data-takes-pictures={takesPictures || undefined} onKeyDown={onKeyDown}>
        {area}
      </div>
      {dialog?.kind === 'link' && createPortal(<LinkDialog onAnswer={answerLink} />, document.body)}
      {dialog?.kind === 'table' && createPortal(<TableDialog onAnswer={answerTable} />, document.body)}
    </>
  );
}
