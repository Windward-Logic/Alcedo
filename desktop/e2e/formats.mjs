// Switching a new mail between plain text, HTML and Markdown in the real app,
// on mock data (task 3.4): HTML is written in the shared editor frame; leaving
// HTML with formatting asks first, Cancel keeps it, Switch keeps the words;
// Markdown's toolbar marks up the selection through Rust and its preview is a
// document from Rust that runs nothing.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh formats.mjs.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const CONTROL = '';

const app = await openApp(application);
try {
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const value = (script) => app.run(`return ${script}`);
  const format = () => value(`document.querySelector('.composer-format select')?.value ?? ''`);
  const formatIs = (wanted) => waitUntil(`the format to be ${wanted}`, async () => (await format()) === wanted);
  const chooseFormat = (wanted) =>
    app.run(`const box = document.querySelector('.composer-format select');
      box.value = '${wanted}';
      box.dispatchEvent(new Event('change', { bubbles: true }));`);
  const textBody = () => value(`document.querySelector('textarea[aria-label="Message body"]')?.value ?? null`);
  /** The editor frame's body, read inside the frame. */
  const editorHtml = async () => {
    await app.frame(await element('iframe.editor-frame'));
    try {
      return await value(`document.getElementById('editor')?.innerHTML ?? ''`);
    } finally {
      await app.topFrame();
    }
  };
  const press = (keys) =>
    app.request('POST', '/actions', {
      actions: [{ type: 'key', id: 'keyboard', actions: keys.flatMap((key) => [{ type: 'keyDown', value: key }, { type: 'keyUp', value: key }]) }],
    });
  const chord = (modifier, key) =>
    app.request('POST', '/actions', {
      actions: [
        {
          type: 'key',
          id: 'keyboard',
          actions: [
            { type: 'keyDown', value: modifier },
            { type: 'keyDown', value: key },
            { type: 'keyUp', value: key },
            { type: 'keyUp', value: modifier },
          ],
        },
      ],
    });
  const question = () => value(`document.querySelector('.dialog h2')?.textContent ?? ''`);

  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => value(`document.querySelector('${compose}')?.disabled === false`), 30_000);
  await clickOn(compose);
  await formatIs('plain');

  // HTML: the shared editor, bold through Ctrl+B in the frame.
  await chooseFormat('html');
  await formatIs('html');
  await waitUntil('the editor frame', () => value(`Boolean(document.querySelector('iframe.editor-frame'))`));
  // The page loads the body into the editor once it is ready (an empty
  // message converts to an empty paragraph); typing before that is replaced.
  await waitUntil('the body in the editor', async () => {
    try {
      return (await editorHtml()) !== '';
    } catch {
      return false;
    }
  });
  await app.run(`document.querySelector('iframe.editor-frame').scrollIntoView({ block: 'center' })`);
  await app.frame(await element('iframe.editor-frame'));
  // The caret goes to the empty line above the signature (a click would land
  // after it, in the empty space below).
  await app.run(`const box = document.getElementById('editor');
    box.focus();
    const range = document.createRange();
    range.selectNodeContents(box.firstElementChild);
    range.collapse(true);
    getSelection().removeAllRanges();
    getSelection().addRange(range);`);
  await chord(CONTROL, 'b');
  await press([...'Bold words']);
  await app.topFrame();
  await waitUntil('bold text in the editor', async () => /<(b|strong)>Bold words<\/(b|strong)>/.test(await editorHtml()));

  // The toolbar acts on the selection in the frame: Italic, then a link from
  // the page's Insert link dialog.
  const selectInEditor = async (word) => {
    await app.frame(await element('iframe.editor-frame'));
    await app.run(`const walker = document.createTreeWalker(document.getElementById('editor'), NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode()) && !node.data.includes('${word}'));
      const range = document.createRange();
      range.setStart(node, node.data.indexOf('${word}'));
      range.setEnd(node, node.data.indexOf('${word}') + ${word.length});
      document.getElementById('editor').focus();
      getSelection().removeAllRanges();
      getSelection().addRange(range);`);
    await app.topFrame();
  };
  await selectInEditor('words');
  await clickOn('.composer-tools button[aria-label="Italic (Ctrl+I)"]');
  await waitUntil('the selection in italics', async () => /<(i|em)>words<\/(i|em)>/.test(await editorHtml()));
  await selectInEditor('Bold');
  await clickOn('.composer-tools button[aria-label="Insert link (Ctrl+K)"]');
  await waitUntil('the link dialog', async () => (await value(`document.querySelector('.dialog h2')?.textContent ?? ''`)) === 'Insert link');
  await app.type(await element('.dialog input[type="url"]'), 'https://example.com/');
  await clickOn('.dialog button[type="submit"]');
  await waitUntil('the link in the editor', async () => /<a href="https:\/\/example\.com\/">Bold<\/a>/.test(await editorHtml()));

  // A tool menu opened with the caret in the frame takes the keyboard:
  // Escape closes it and does not discard the message.
  await selectInEditor('words');
  await clickOn('.composer-tools button[aria-label="Heading"]');
  await waitUntil('the heading menu', () => value(`document.activeElement?.getAttribute('role') === 'menuitem'`));
  await press(['\uE00C']);
  await waitUntil('the menu to close', () => value(`document.querySelector('.composer-tools [role="menu"]') === null`));
  if ((await question()) !== '' || !(await value(`Boolean(document.querySelector('.composer:not([hidden])'))`))) {
    throw new Error('Escape in the heading menu reached the composer');
  }

  // Plain text would lose the bold: asked first; Cancel keeps HTML.
  await chooseFormat('plain');
  await waitUntil('the question', async () => (await question()) === 'Switch to Plain Text?');
  await clickOn('.dialog-buttons button:not(.destructive)');
  await waitUntil('the question to close', async () => (await question()) === '');
  await formatIs('html');
  if (!/<(i|em)>words<\/(i|em)>/.test(await editorHtml())) throw new Error('Cancel lost the text');

  // Switch keeps the words.
  await chooseFormat('plain');
  await waitUntil('the question again', async () => (await question()) === 'Switch to Plain Text?');
  await clickOn('.dialog-buttons .destructive');
  await formatIs('plain');
  await waitUntil('the words as plain text', async () => /^Bold\b.*\bwords\s*-- \nAlice\nSent from Alcedo$/s.test((await textBody())?.trim() ?? '')).catch(async (error) => {
    throw new Error(`${error.message}: ${JSON.stringify(await textBody())}`);
  });

  // And back to HTML, with nothing to ask.
  await chooseFormat('html');
  await formatIs('html');
  await waitUntil('the words in the editor again', async () => {
    try {
      return /Bold words/.test(await editorHtml());
    } catch {
      return false;
    }
  });
  if ((await question()) !== '') throw new Error('plain text to HTML asked a question');

  // Markdown: the toolbar marks up the selection through Rust.
  await chooseFormat('markdown');
  await formatIs('markdown');
  await waitUntil('the words as Markdown', async () => /words/.test((await textBody()) ?? ''));
  await app.run(`const box = document.querySelector('textarea[aria-label="Message body"]');
    box.focus();
    box.setSelectionRange(box.value.lastIndexOf('words'), box.value.lastIndexOf('words') + 5);`);
  await clickOn('.composer-tools button[aria-label="Italic (Ctrl+I)"]');
  await waitUntil('the selection in italics', async () => /\*words\*/.test((await textBody()) ?? ''));

  // The preview is Rust's document, in a frame that runs nothing.
  await clickOn('.composer-tools button[aria-label="Preview (Ctrl+Shift+P)"]');
  await waitUntil('the preview', () => value(`Boolean(document.querySelector('iframe.composer-preview'))`));
  const preview = await element('iframe.composer-preview');
  const sandbox = await value(`document.querySelector('iframe.composer-preview').getAttribute('sandbox')`);
  if (sandbox.includes('allow-scripts')) throw new Error(`the preview may run scripts: ${sandbox}`);
  await app.frame(preview);
  const rendered = await waitUntil('the rendered preview', () => value(`document.querySelector('em')?.textContent ?? ''`));
  await app.topFrame();
  if (rendered !== 'words') throw new Error(`the preview shows ${rendered}`);
  await clickOn('.composer-tools button[aria-label="Preview (Ctrl+Shift+P)"]');
  await waitUntil('the text again', async () => (await textBody()) !== null);

  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
