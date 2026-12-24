import { useEffect, useEffectEvent, useImperativeHandle, useRef, type Ref } from 'react';

import { type EditorEvent, type EditorKey, EditorChannel } from '../editor/editorChannel';
import { t } from '../i18n/t';
import { useTheme } from '../theme';

/**
 * Exactly these sandbox flags. Scripts: the editor's own file (its policy
 * allows no other). Same origin: the frame keeps the mail origin, which the
 * page checks on every message and which `script-src 'self'` needs; it is not
 * the page's origin, so the frame still cannot reach into the page. No top
 * navigation, popups, forms or modal dialogs.
 */
export const EDITOR_FRAME_SANDBOX = 'allow-scripts allow-same-origin';

/** GNOME's editor calls for the body (`compose_html.rs`), by the page. */
export interface EditorHandle {
  exec(command: string, value?: string | null): void;
  insertHTML(html: string): void;
  wrapTag(tag: string): void;
  applyLineSpacing(multiplier: string): void;
  getHtml(): Promise<string>;
  setHtml(html: string, focusAtStart: boolean): void;
  placeCaretAt(x: number, y: number): void;
  focus(): void;
  scrollToStart(): void;
}

interface Props {
  /** The editor page on the mail origin (`…/compose/<id>`). */
  src: string;
  /** The editor's text size in pixels (GNOME's `editor-font-size`). */
  fontPx: number;
  /** Whether misspelled words are underlined (GNOME's `spell-check-inline`). */
  spellCheck?: boolean;
  ref?: Ref<EditorHandle>;
  onReady?(): void;
  /** The body as HTML, after each change in the editor. */
  onHtml?(html: string): void;
  /** A key the page acts on, pressed while the keyboard is in the frame. */
  onKey?(key: EditorKey): void;
  /** A picture was pasted into the frame. */
  onImage?(image: Blob): void;
  /** The letters of the composer's tools: Ctrl+Shift with one of them, in
   * the frame, goes to `onToolKey`. Empty (no tools) changes nothing. */
  toolLetters?: string;
  onToolKey?(letter: string): void;
}

/** A call whose answer nobody waits for; a closed editor just drops it. */
function fire(promise: Promise<unknown>): void {
  promise.catch(() => undefined);
}

/** The compose editor frame and the calls the page makes on it. */
// eslint-disable-next-line max-lines-per-function
export function EditorHost({
  src,
  fontPx,
  spellCheck = true,
  ref,
  onReady,
  onHtml,
  onKey,
  onImage,
  toolLetters = '',
  onToolKey,
}: Props) {
  const frame = useRef<HTMLIFrameElement>(null);
  const channel = useRef<EditorChannel | null>(null);
  /** The letters the frame has now; a frame that loads again has none. */
  const givenLetters = useRef('');
  const sendToolLetters = () => {
    const current = channel.current;
    if (!current || toolLetters === givenLetters.current) return;
    givenLetters.current = toolLetters;
    fire(current.call('setToolKeys', toolLetters));
  };
  // The window's theme as Rust resolved it, not the system's.
  const dark = useTheme() === 'dark';
  /** The frame's policy blocks scripts from outside it, so its colours, text
   * size and spell checking go as calls, on every load of the page and on
   * every change. */
  const sendLook = () => {
    const current = channel.current;
    if (!current) return;
    fire(current.call('setTheme', dark));
    fire(current.call('setFontSize', fontPx));
    fire(current.call('setSpellCheck', spellCheck));
  };
  const onEvent = useEffectEvent((event: EditorEvent) => {
    if (event.type === 'html') return onHtml?.(event.html);
    if (event.type === 'key') return onKey?.(event.key);
    if (event.type === 'toolKey') return onToolKey?.(event.letter);
    if (event.type === 'image') return onImage?.(event.image);
    sendLook();
    givenLetters.current = '';
    sendToolLetters();
    onReady?.();
  });
  const onLookChange = useEffectEvent(sendLook);
  const onToolLettersChange = useEffectEvent(sendToolLetters);

  useEffect(() => {
    const current = new EditorChannel(src, () => frame.current?.contentWindow ?? null, onEvent);
    channel.current = current;
    const receive = (event: MessageEvent) => current.receive(event);
    window.addEventListener('message', receive);
    return () => {
      window.removeEventListener('message', receive);
      current.reset();
      channel.current = null;
    };
  }, [src]);

  // After the channel above; a call made before the page is ready waits.
  useEffect(() => onLookChange(), [dark, fontPx, spellCheck]);
  useEffect(() => onToolLettersChange(), [toolLetters]);

  useImperativeHandle(ref, (): EditorHandle => {
    const call: EditorChannel['call'] = (name, ...args) =>
      channel.current ? channel.current.call(name, ...args) : Promise.reject(new Error('the editor closed'));
    return {
      exec: (command, value = null) => fire(call('exec', command, value)),
      insertHTML: (html) => fire(call('insertHTML', html)),
      wrapTag: (tag) => fire(call('wrapTag', tag)),
      applyLineSpacing: (multiplier) => fire(call('applyLineSpacing', multiplier)),
      getHtml: async () => {
        const html = await call('getHtml');
        return typeof html === 'string' ? html : '';
      },
      setHtml: (html, focusAtStart) => fire(call('setHtml', html, focusAtStart)),
      placeCaretAt: (x, y) => fire(call('placeCaretAt', x, y)),
      focus: () => fire(call('focus')),
      scrollToStart: () => fire(call('scrollToStart')),
    };
  }, []);

  return (
    <iframe
      key={src}
      ref={frame}
      className="editor-frame"
      title={t('Message body')}
      src={src}
      sandbox={EDITOR_FRAME_SANDBOX}
      referrerPolicy="no-referrer"
    />
  );
}
