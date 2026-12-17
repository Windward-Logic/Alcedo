// The app page's side of the compose editor frame (`editor.js`, shared with
// the GNOME app). The frame gets no Tauri IPC; it and the page talk with
// postMessage only. Every message is checked for the frame's exact origin AND
// for coming from the frame's own window: another frame on the same origin, or
// any other window, is ignored.

/** The calls the GNOME app makes on the editor, by the same names. */
export const EDITOR_CALLS = [
  'exec',
  'insertHTML',
  'wrapTag',
  'applyLineSpacing',
  'getHtml',
  'setHtml',
  'placeCaretAt',
  'focus',
  'scrollToStart',
  'setTheme',
  'setFontSize',
  'setSpellCheck',
  'setToolKeys',
] as const;

export type EditorCall = (typeof EDITOR_CALLS)[number];

type Argument = string | number | boolean | null;

/** Keys pressed in the frame that the page acts on (`editor.js` sends only these). */
export const EDITOR_KEYS = ['escape', 'link', 'source', 'send'] as const;

export type EditorKey = (typeof EDITOR_KEYS)[number];

/** What the editor tells the page: it is ready for calls; the body changed; a
 * key the page acts on was pressed; a picture was pasted (the file itself, not
 * its bytes: the page reads it only if it is small enough). */
export type EditorEvent =
  | { type: 'ready' }
  | { type: 'html'; html: string }
  | { type: 'key'; key: EditorKey }
  /** Ctrl+Shift with a letter the page gave `setToolKeys`. */
  | { type: 'toolKey'; letter: string }
  | { type: 'image'; image: Blob };

const isEditorKey = (value: unknown): value is EditorKey => EDITOR_KEYS.some((key) => key === value);

const isLetter = (value: unknown): value is string => typeof value === 'string' && /^[a-z]$/.test(value);

type FromEditor = EditorEvent | { type: 'result'; id: number; value: unknown };

interface Waiting {
  resolve(value: unknown): void;
  reject(reason: Error): void;
}

/**
 * `scheme://host[:port]` of `src`. `URL.origin` is `"null"` for a custom
 * scheme such as `alcedo-mail:`, while the browser gives such a frame's
 * messages that very `scheme://host` as their origin.
 */
export function frameOrigin(src: string): string {
  const url = new URL(src);
  return `${url.protocol}//${url.host}`;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

/** The message's data when it has one of the shapes the editor sends. */
function readMessage(data: unknown): FromEditor | null {
  if (!isObject(data)) return null;
  switch (data.type) {
    case 'ready':
      return { type: 'ready' };
    case 'html':
      return typeof data.html === 'string' ? { type: 'html', html: data.html } : null;
    case 'key':
      if (data.key === 'tool') return isLetter(data.letter) ? { type: 'toolKey', letter: data.letter } : null;
      return isEditorKey(data.key) ? { type: 'key', key: data.key } : null;
    case 'image':
      return data.image instanceof Blob ? { type: 'image', image: data.image } : null;
    case 'result':
      return typeof data.id === 'number' ? { type: 'result', id: data.id, value: data.value } : null;
    default:
      return null;
  }
}

/**
 * One editor frame's messages. `frameWindow` gives the frame's window as it is
 * now (it changes when the frame loads again). Calls made before the editor
 * says it is ready wait, in order, as the GNOME host keeps the first body
 * until its page has loaded.
 */
export class EditorChannel {
  private readonly origin: string;
  private ready = false;
  private nextId = 1;
  private readonly queued: { id: number; name: EditorCall; args: Argument[] }[] = [];
  private readonly waiting = new Map<number, Waiting>();

  constructor(
    src: string,
    private readonly frameWindow: () => Window | null,
    private readonly onEvent: (event: EditorEvent) => void,
  ) {
    this.origin = frameOrigin(src);
  }

  /** Give every `message` event of the page's window here. */
  receive(event: MessageEvent): void {
    const frame = this.frameWindow();
    if (frame === null || event.source !== frame || event.origin !== this.origin) return;
    const message = readMessage(event.data);
    if (message === null) return;
    if (message.type === 'result') {
      const waiting = this.waiting.get(message.id);
      this.waiting.delete(message.id);
      waiting?.resolve(message.value);
      return;
    }
    if (message.type === 'ready') this.becomeReady();
    this.onEvent(message);
  }

  /** Run `name` in the editor; the promise has its result (`getHtml`). */
  call(name: EditorCall, ...args: Argument[]): Promise<unknown> {
    const id = this.nextId++;
    const result = new Promise<unknown>((resolve, reject) => this.waiting.set(id, { resolve, reject }));
    if (this.ready) this.post(id, name, args);
    else this.queued.push({ id, name, args });
    return result;
  }

  /** The frame went away or loads again: nothing waiting will be answered. */
  reset(): void {
    this.ready = false;
    this.queued.length = 0;
    this.rejectWaiting();
  }

  private rejectWaiting(): void {
    for (const waiting of this.waiting.values()) waiting.reject(new Error('the editor closed'));
    this.waiting.clear();
  }

  private becomeReady(): void {
    // A second "ready" means the frame loaded again: what it was asked before
    // is gone with the old page.
    if (this.ready) this.rejectWaiting();
    this.ready = true;
    for (const { id, name, args } of this.queued.splice(0)) this.post(id, name, args);
  }

  private post(id: number, name: EditorCall, args: Argument[]): void {
    const frame = this.frameWindow();
    if (frame === null) {
      this.waiting.get(id)?.reject(new Error('the editor closed'));
      this.waiting.delete(id);
      return;
    }
    frame.postMessage({ type: 'call', id, name, args }, this.origin);
  }
}
