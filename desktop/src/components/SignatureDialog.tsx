// GNOME's signature dialog (`signature_dialog.rs`): the shared HTML editor
// frame with the HTML formatting tools and the HTML source, and under it the
// signature as a plain-text mail carries it. Rust cleans every piece of HTML
// this sends before keeping or showing it; the preview is plain text.
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import type { SignatureDialogDto } from '../bindings/SignatureDialogDto';
import { type EditorKey, frameOrigin } from '../editor/editorChannel';
import { imagesAsHtml, toHeld, toServed } from '../editor/inlineImages';
import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import { HtmlFormatTools, Tool, type ToolAction } from './ComposeToolbar';
import { EditorHost, type EditorHandle } from './EditorHost';
import { Icon } from './Icon';
import { LinkDialog, TableDialog, type TableShape } from './InsertDialogs';
import { DialogToast } from './rows';

interface Props {
  dialog: SignatureDialogDto;
  fontPx: number;
  spellCheck: boolean;
  /** Sends in order (the window's queue). */
  send(intent: Intent): void;
}

type Insert = 'link' | 'table' | null;

/** Give it the dialog's id as `key`. */
// eslint-disable-next-line max-lines-per-function
export function SignatureDialog({ dialog, fontPx, spellCheck, send }: Props) {
  const ipc = useIpc();
  const { id, labels } = dialog;
  const editor = useRef<EditorHandle>(null);
  const box = useRef<HTMLDivElement>(null);
  const isEditorReady = useRef(false);
  /** The HTML as the page last had it from the editor (pictures named as
   * Rust names them). */
  const typed = useRef(dialog.html);
  const [source, setSource] = useState<string | null>(null);
  const [insert, setInsert] = useState<Insert>(null);
  const mailOrigin = frameOrigin(dialog.editor_url);
  const isSource = source !== null;

  const load = (html: string) => {
    typed.current = html;
    editor.current?.setHtml(toServed(html, mailOrigin), false);
  };
  // HTML Rust wrote (the source made safe) goes into the editor.
  useEffect(() => {
    if (isEditorReady.current) load(dialog.html);
    // Only a new revision means new HTML; `dialog.html` alone is an echo.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dialog.revision]);
  const onReady = () => {
    isEditorReady.current = true;
    load(dialog.html);
    editor.current?.focus();
  };
  // Pictures Rust has read go in at the caret, once for each request.
  const insertedRequest = useRef(dialog.inline_request);
  useEffect(() => {
    if (dialog.inline_request === insertedRequest.current) return;
    insertedRequest.current = dialog.inline_request;
    if (dialog.inline_images.length === 0) return;
    editor.current?.insertHTML(imagesAsHtml(dialog.inline_images, mailOrigin));
    editor.current?.focus();
    // Only a new request inserts; the pictures are read as they are then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dialog.inline_request]);
  const onHtml = (shown: string) => {
    const html = toHeld(shown, mailOrigin);
    if (html === typed.current) return;
    typed.current = html;
    send({ type: 'TypeSignature', dialog: id, html });
  };

  /** A picture pasted into the editor goes to Rust as raw bytes, as the
   * composer's does; a bigger one is only reported. Rust checks both again. */
  const pasteImage = async (image: Blob) => {
    if (image.size > dialog.max_pasted_image_bytes) return send({ type: 'PastedImageTooLarge', id });
    const bytes = new Uint8Array(await image.arrayBuffer());
    await ipc.attachPasted(id, bytes).catch((error: unknown) => console.debug('paste refused', error));
  };

  const close = () => send({ type: 'CloseSignatureDialog', dialog: id });
  const save = async () => {
    let html = source;
    if (html === null) {
      const shown = await editor.current?.getHtml().catch(() => null);
      html = shown === null || shown === undefined ? typed.current : toHeld(shown, mailOrigin);
    }
    send({ type: 'SaveSignature', dialog: id, html });
  };
  const showSource = (shown: boolean) => {
    if (shown) {
      // The source view replaces the frame; a new one loads when it is left.
      isEditorReady.current = false;
      setSource(typed.current);
      return;
    }
    if (source !== null) send({ type: 'LeaveSignatureSource', dialog: id, html: source });
    setSource(null);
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
      case 'link':
        return setInsert('link');
      case 'table':
        return setInsert('table');
      case 'image':
        return send({ type: 'InsertSignatureImage', dialog: id });
      case 'source':
        return showSource(!isSource);
      default:
        return undefined;
    }
  };
  const answerLink = (url: string | null) => {
    setInsert(null);
    if (url === null) return;
    editor.current?.exec('createLink', url);
    editor.current?.focus();
  };
  const answerTable = (shape: TableShape | null) => {
    setInsert(null);
    if (shape) void insertTable(shape);
  };
  const onEditorKey = (key: EditorKey) => {
    if (key === 'escape') close();
    else if (key === 'link') act({ kind: 'link' });
    else if (key === 'source') showSource(true);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(box.current?.querySelectorAll<HTMLElement>('textarea, iframe, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    } else if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'h' && isSource) {
      event.preventDefault();
      showSource(false);
    }
  };

  return createPortal(
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog signature-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="signature-title"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <header className="dialog-header">
          <button type="button" className="pill" onClick={close}>
            {labels.cancel}
          </button>
          <h2 id="signature-title">{labels.title}</h2>
          <button type="button" className="pill suggested" onClick={() => void save()}>
            {labels.save}
          </button>
          <button type="button" className="round-close" aria-label={labels.close} title={labels.close} onClick={close}>
            <Icon name="close" />
          </button>
        </header>
        <div className="signature-page">
          <div className="composer-tools" role="toolbar" aria-label={t('Formatting toolbar')}>
            <HtmlFormatTools isLocked={isSource} onAction={act} />
            <Tool glyph="source" label={t('HTML source (Ctrl+Shift+H)')} pressed={isSource} onPress={() => act({ kind: 'source' })} />
          </div>
          <div className="signature-body">
            {isSource ? (
              <textarea
                className="composer-body composer-source"
                aria-label={t('HTML source')}
                spellCheck={false}
                style={{ fontSize: fontPx }}
                value={source ?? ''}
                onChange={(event) => setSource(event.target.value)}
              />
            ) : (
              <EditorHost
                ref={editor}
                src={dialog.editor_url}
                fontPx={fontPx}
                spellCheck={spellCheck}
                onReady={onReady}
                onHtml={onHtml}
                onKey={onEditorKey}
                onImage={(image) => void pasteImage(image)}
              />
            )}
          </div>
          <span className="signature-preview-title">{labels.plain_text_mail}</span>
          <pre className="signature-preview" aria-label={labels.preview}>
            {dialog.preview}
          </pre>
        </div>
        <DialogToast toast={dialog.toast} />
      </div>
      {insert === 'link' && <LinkDialog onAnswer={answerLink} />}
      {insert === 'table' && <TableDialog onAnswer={answerTable} />}
    </div>,
    document.body,
  );
}
