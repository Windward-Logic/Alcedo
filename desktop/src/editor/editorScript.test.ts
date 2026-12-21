import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { fakeDataTransfer } from '../test/fakeDataTransfer';
import editorPage from '../../../data/resources/compose/editor.html?raw';
import editorScript from '../../../data/resources/compose/editor.js?raw';

/** The editor page's body, with its script run in this window, as the
 * GNOME app and the desktop frame both run it. `execCommand` records what it
 * is asked to do: jsdom has no editing commands. */
function loadEditor() {
  const body = /<body>([\s\S]*)<\/body>/.exec(editorPage)?.[1] ?? '';
  document.body.innerHTML = body.replace(/<script[\s\S]*?<\/script>/g, '');
  const commands: { command: string; value: unknown }[] = [];
  document.execCommand = ((command: string, _ui?: boolean, value?: string) => {
    commands.push({ command, value });
    return true;
  }) as typeof document.execCommand;
  new Function(editorScript)();
  const compose = (window as unknown as { alcedoCompose: { wrapTag(tag: string): void; insertHTML(html: string): void } }).alcedoCompose;
  return { compose, commands };
}

function selectText(text: string) {
  const editor = document.getElementById('editor')!;
  editor.textContent = text;
  const range = document.createRange();
  range.selectNodeContents(editor);
  const selection = window.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
}

describe('the editor page', () => {
  it('wraps selected text that looks like markup as text, not as markup', () => {
    const { compose, commands } = loadEditor();
    selectText('Vec<u8> & <img src=x onerror=alert(1)>');

    compose.wrapTag('code');

    const inserted = commands.filter((c) => c.command === 'insertHTML').map((c) => c.value);
    expect(inserted).toEqual(['<code>Vec&lt;u8&gt; &amp; &lt;img src=x onerror=alert(1)&gt;</code>']);
  });

  // Without a caret `insertHTML` does nothing: a picture dropped on a body
  // nobody has clicked in was lost.
  it('puts what is inserted at the start when the editor has no caret', () => {
    const { compose, commands } = loadEditor();
    const editor = document.getElementById('editor')!;
    window.getSelection()!.removeAllRanges();
    let caretIn: Node | null = null;
    const record = document.execCommand;
    document.execCommand = ((...args: Parameters<typeof record>) => {
      caretIn = window.getSelection()!.anchorNode;
      return record.apply(document, args);
    }) as typeof document.execCommand;

    compose.insertHTML('<img alt="p">');

    expect(commands.map((c) => c.command)).toContain('insertHTML');
    expect(editor.contains(caretIn)).toBe(true);
  });

  describe('a drag over the body', () => {
    // The page's listeners sit on the document, which the tests share.
    const listeners: Parameters<Document['addEventListener']>[] = [];
    beforeEach(() => {
      const add = document.addEventListener.bind(document);
      vi.spyOn(document, 'addEventListener').mockImplementation((...args: Parameters<Document['addEventListener']>) => {
        listeners.push(args);
        add(...args);
      });
    });
    afterEach(() => {
      vi.restoreAllMocks();
      for (const args of listeners.splice(0)) document.removeEventListener(...args);
    });
    const FILE = { 'text/uri-list': '' };
    it.each([
      ['takes a file, which WebKitGTK names only by address', 'X11; Linux x86_64', FILE, true],
      ['leaves a link to the editor elsewhere', 'Macintosh; Intel Mac OS X 10_15_7', FILE, false],
      ['takes a file elsewhere', 'Macintosh; Intel Mac OS X 10_15_7', { Files: '' }, true],
      ['leaves dragged text to the editor', 'X11; Linux x86_64', { 'text/plain': '' }, false],
    ])('%s', (_what, userAgent, types, isTaken) => {
      vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(userAgent);
      loadEditor();
      const editor = document.getElementById('editor')!;
      // WebKit sends only "dragenter" for the first movement over an element.
      for (const name of ['dragenter', 'dragover']) {
        const event = Object.assign(new Event(name, { bubbles: true, cancelable: true }), {
          dataTransfer: fakeDataTransfer(types),
        });
        editor.dispatchEvent(event);
        expect(event.defaultPrevented).toBe(isTaken);
      }
    });
  });
});
