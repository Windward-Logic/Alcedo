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
  const compose = (window as unknown as { alcedoCompose: { wrapTag(tag: string): void } }).alcedoCompose;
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
});
