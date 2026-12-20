import editorPage from '../../../data/resources/compose/editor.html?raw';
import editorScript from '../../../data/resources/compose/editor.js?raw';

// The page keeps its own undo history, as the browser's stack breaks when
// the script replaces nodes itself.

/** What the tests reach inside the script's own scope. */
const INTERNALS = `
return {
  setHost: function (origin) { FRAME_HOST_ORIGIN = origin; },
  capBytes: function (bytes) { HISTORY_MAX_BYTES = bytes; },
  history: function () { return undoHistory; },
  resize: {
    start: function (img) {
      selectImgNode(img);
      activeImg = img;
      var handle = { setPointerCapture: function () {}, releasePointerCapture: function () {} };
      beginImgResize({ button: 0, target: handle, pointerId: 1, clientX: 100 }, 'se');
      moveImgResize({ clientX: 60 });
    },
    end: function () { endImgResize(true); },
    reset: function (img) { selectImgNode(img); resetImgSize(img); },
    isActive: function () { return resizeState !== null; },
  },
};`;

interface Compose {
  getHtml(): string;
  setHtml(html: string, focusAtStart: boolean): void;
  undo(): boolean;
  redo(): boolean;
  exec(command: string, value: string): void;
  applyLineSpacing(value: string): void;
  setFontSize(px: number): void;
  historyDepth(): { undo: number; redo: number };
}

interface History {
  undo: { html: string }[];
  redo: { html: string }[];
  bytes: number;
}

interface Internals {
  setHost(origin: string): void;
  capBytes(bytes: number): void;
  history(): History;
  resize: {
    start(img: HTMLImageElement): void;
    end(): void;
    reset(img: HTMLImageElement): void;
    isActive(): boolean;
  };
}

const editorElement = () => document.getElementById('editor')!;

/** Text at the caret, as `insertText` puts it there. */
function insertAtCaret(text: string) {
  const selection = window.getSelection()!;
  const { anchorNode, anchorOffset } = selection;
  if (anchorNode && anchorNode.nodeType === Node.TEXT_NODE && editorElement().contains(anchorNode)) {
    (anchorNode as Text).insertData(anchorOffset, text);
    selection.collapse(anchorNode, anchorOffset + text.length);
    return;
  }
  const node = document.createTextNode(text);
  editorElement().appendChild(node);
  selection.collapse(node, text.length);
}

/** Typing, with the two events a browser fires around it. */
function type(text: string) {
  const init = { inputType: 'insertText', bubbles: true, cancelable: true };
  editorElement().dispatchEvent(new InputEvent('beforeinput', init));
  insertAtCaret(text);
  editorElement().dispatchEvent(new InputEvent('input', init));
}

function loadEditor() {
  const body = /<body>([\s\S]*)<\/body>/.exec(editorPage)?.[1] ?? '';
  document.body.innerHTML = body.replace(/<script[\s\S]*?<\/script>/g, '');
  window.getSelection()!.removeAllRanges();
  // jsdom has no editing commands: only `insertText` needs one here.
  document.execCommand = ((command: string, _ui?: boolean, value?: string) => {
    if (command === 'insertText') type(value ?? '');
    return true;
  }) as typeof document.execCommand;
  const internals = new Function(editorScript + INTERNALS)() as Internals;
  const compose = (window as unknown as { alcedoCompose: Compose }).alcedoCompose;
  // jsdom moves the selection to the start on focus; a browser keeps it.
  editorElement().focus = () => {};
  // jsdom only says it cannot scroll.
  window.scrollTo = () => {};
  return { compose, internals };
}

function select(start: [Node, number], end: [Node, number] = start) {
  window.getSelection()!.setBaseAndExtent(start[0], start[1], end[0], end[1]);
}

const textOfBlock = (index: number) => editorElement().childNodes[index]!.firstChild!;

interface Chord {
  key: string;
  code?: string;
  shift?: boolean;
}

function pressCtrl({ key, code = '', shift = false }: Chord) {
  editorElement().dispatchEvent(
    new KeyboardEvent('keydown', {
      key,
      code,
      ctrlKey: true,
      shiftKey: shift,
      bubbles: true,
      cancelable: true,
    }),
  );
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('the editor page’s undo history', () => {
  it('undoes a burst of typing as one step and redoes it', () => {
    const { compose } = loadEditor();
    type('a');
    type('b');
    type('c');
    expect(compose.historyDepth()).toEqual({ undo: 1, redo: 0 });

    compose.undo();
    expect(compose.getHtml()).toBe('');
    compose.redo();
    expect(compose.getHtml()).toBe('abc');
  });

  it('starts a new step after a pause in typing', () => {
    const { compose } = loadEditor();
    type('one');
    vi.advanceTimersByTime(2000);
    type(' two');

    compose.undo();

    expect(compose.getHtml()).toBe('one');
  });

  it('drops what could be redone once something new is typed', () => {
    const { compose } = loadEditor();
    type('hello');
    compose.undo();

    type('other');

    expect(compose.historyDepth()).toEqual({ undo: 1, redo: 0 });
  });

  it('forgets the history of a replaced body', () => {
    const { compose } = loadEditor();
    type('old draft');

    compose.setHtml('<div>new draft</div>', false);

    expect(compose.undo()).toBe(false);
    expect(compose.getHtml()).toBe('<div>new draft</div>');
  });

  it.each<[string, Chord, Chord]>([
    ['Ctrl+Z and Ctrl+Shift+Z', { key: 'z' }, { key: 'Z', shift: true }],
    ['Ctrl+Y as redo', { key: 'z' }, { key: 'y' }],
    ['a non-Latin layout by the physical key', { key: 'я', code: 'KeyZ' }, { key: 'Я', code: 'KeyZ', shift: true }],
    ['a Latin layout by the printed letter', { key: 'z', code: 'KeyY' }, { key: 'y', code: 'KeyZ' }],
  ])('follows %s', (_name, undo, redo) => {
    const { compose } = loadEditor();
    type('hello');

    pressCtrl(undo);
    expect(compose.getHtml()).toBe('');
    pressCtrl(redo);
    expect(compose.getHtml()).toBe('hello');
  });

  it('takes over the browser’s own undo', () => {
    const { compose } = loadEditor();
    type('hello');
    const native = new InputEvent('beforeinput', {
      inputType: 'historyUndo',
      bubbles: true,
      cancelable: true,
    });

    editorElement().dispatchEvent(native);

    expect(native.defaultPrevented).toBe(true);
    expect(compose.getHtml()).toBe('');
  });

  it('puts the caret back where it was before the change', () => {
    const { compose } = loadEditor();
    compose.setHtml('<div>top</div><div>bottom</div>', false);
    select([textOfBlock(0), 0]);
    type('X');
    const afterFirst = compose.getHtml();
    vi.advanceTimersByTime(2000);
    select([textOfBlock(1), 6]);
    type('Y');

    compose.undo();

    expect(compose.getHtml()).toBe(afterFirst);
    const selection = window.getSelection()!;
    expect([selection.anchorNode!.textContent, selection.anchorOffset]).toEqual(['bottom', 6]);
  });

  it('restores the selection the spacing menu saw', () => {
    const { compose } = loadEditor();
    compose.setHtml('<div>one</div><div>two</div><div>three</div>', false);
    select([textOfBlock(0), 0], [textOfBlock(2), 5]);
    editorElement().dispatchEvent(new MouseEvent('mouseup', { bubbles: true }));
    // Opening the menu collapses the selection.
    select([textOfBlock(0), 0]);
    compose.applyLineSpacing('2');

    compose.undo();

    const selection = window.getSelection()!;
    expect([selection.anchorNode!.textContent, selection.focusNode!.textContent]).toEqual([
      'one',
      'three',
    ]);
  });

  it('tells the host what an input method and an undo leave behind', () => {
    const { compose, internals } = loadEditor();
    const posted = vi.spyOn(window.parent, 'postMessage').mockImplementation(() => {});
    internals.setHost('http://host.test');
    compose.setHtml('<div>start</div>', false);

    // An input method that writes the text and then ends the composition
    // without a later input event.
    editorElement().innerHTML = '<div>typed</div>';
    editorElement().dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
    expect(posted).toHaveBeenLastCalledWith(
      { type: 'html', html: '<div>typed</div>' },
      'http://host.test',
    );

    compose.undo();
    expect(posted).toHaveBeenLastCalledWith(
      { type: 'html', html: '<div>start</div>' },
      'http://host.test',
    );
  });

  it('keeps the newest 200 steps', () => {
    const { compose } = loadEditor();
    for (let i = 0; i < 205; i += 1) compose.exec('insertText', 'x');
    expect(compose.historyDepth()).toEqual({ undo: 200, redo: 0 });

    while (compose.undo());

    expect(compose.getHtml()).toBe('xxxxx');
  });

  it('counts undo and redo together against the size cap', () => {
    const { compose, internals } = loadEditor();
    internals.capBytes(400);
    const expectCounted = () => {
      const history = internals.history();
      const held = history.undo.concat(history.redo);
      expect(history.bytes).toBe(held.reduce((sum, entry) => sum + entry.html.length * 2, 0));
    };
    for (let i = 0; i < 12; i += 1) {
      compose.exec('insertText', `word${i}`);
      expectCounted();
      expect(internals.history().bytes).toBeLessThanOrEqual(400);
    }

    compose.undo();
    compose.undo();
    expectCounted();
    compose.redo();
    expectCounted();
    compose.exec('insertText', 'fresh');
    expectCounted();
  });
});

describe('a picture in the editor page', () => {
  function loadTextAndImage() {
    const loaded = loadEditor();
    loaded.compose.setHtml('<div>text</div><div><img width="50"></div>', false);
    select([textOfBlock(0), 4]);
    type('X');
    vi.advanceTimersByTime(2000);
    return loaded;
  }

  const image = () => editorElement().querySelector('img')!;

  it.each([
    ['resize', (internals: Internals) => {
      internals.resize.start(image());
      internals.resize.end();
    }],
    ['size reset', (internals: Internals) => internals.resize.reset(image())],
  ])('stays selected when its %s is undone', (_name, change) => {
    const { compose, internals } = loadTextAndImage();
    change(internals);
    expect(compose.getHtml()).not.toContain('width="50"');

    compose.undo();

    expect(compose.getHtml()).toContain('width="50"');
    expect(window.getSelection()!.getRangeAt(0).cloneContents().querySelector('img')).not.toBeNull();
  });

  it.each([
    ['undone', (compose: Compose) => compose.undo()],
    ['replaced', (compose: Compose) => compose.setHtml('<div>new draft</div>', false)],
  ])('is no longer being resized once the body is %s', (_name, change) => {
    const { compose, internals } = loadTextAndImage();
    internals.resize.start(image());

    change(compose);

    expect(internals.resize.isActive()).toBe(false);
  });
});

it('keeps the host’s text size within its limits', () => {
  const { compose } = loadEditor();
  compose.setFontSize(400);
  expect(document.body.style.fontSize).toBe('24px');
});
