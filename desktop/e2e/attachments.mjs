// Files and pictures in the composer, in the real app on mock data (task 3.5).
// The native file dialog cannot be driven, so a debug build answers it from a
// folder (ALCEDO_E2E_PICK_DIR, set by run-e2e.sh; see src-tauri/app/src/e2e_files.rs,
// which a release binary does not hold). The check:
// - attaches two files, removes one, and attaches a risky one (a warning);
// - pastes a picture into the HTML editor frame: it arrives in Rust as raw bytes
//   (a JSON array would be refused), is held there and shows in the editor
//   from the app's own address, while the body keeps GNOME's `alcedo-cid://`;
// - refuses a pasted picture over the limit without sending it;
// - inserts a picture with the Insert image button;
// - leaving HTML turns the pictures into attachments.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh attachments.mjs.
import { mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const pickDir = process.env.ALCEDO_E2E_PICK_DIR;
if (!pickDir) throw new Error('ALCEDO_E2E_PICK_DIR is not set (run-e2e.sh sets it)');

const PNG_BASE64 =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';

/** What the "dialog" will answer: exactly these files. */
function offer(files) {
  mkdirSync(pickDir, { recursive: true });
  for (const name of readdirSync(pickDir)) rmSync(join(pickDir, name));
  for (const [name, content] of Object.entries(files)) writeFileSync(join(pickDir, name), content);
}

const app = await openApp(application);
try {
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const value = (script) => app.run(`return ${script}`);
  const chips = () =>
    value(`Array.from(document.querySelectorAll('.composer-attachment')).map((chip) => ({
      text: chip.textContent, risky: chip.classList.contains('is-risky') }))`);
  const chipCount = async () => (await chips()).length;
  const chipsAre = (what, count) =>
    waitUntil(what, async () => (await chipCount()) === count).catch(async (error) => {
      // A timeout alone says nothing about which link broke: add what the page shows.
      const shown = await value(`JSON.stringify({
        composers: document.querySelectorAll('.composer').length,
        hidden: document.querySelector('.composer')?.hidden,
        chips: Array.from(document.querySelectorAll('.composer-attachment')).map((chip) => chip.textContent),
        toasts: Array.from(document.querySelectorAll('.toast-text')).map((toast) => toast.textContent) })`);
      throw new Error(`${error.message}; the page: ${shown}`);
    });
  // The composer settles for a moment after it opens (start-up answers still
  // arrive: From, identities, the folder on screen); a click that lands while
  // the tools row moves can miss its button, and a miss leaves no trace.
  const stillAt = async (selector) => {
    const place = () => value(`JSON.stringify(document.querySelector('${selector}')?.getBoundingClientRect())`);
    return waitUntil(`${selector} to stand still`, async () => {
      const before = await place();
      await pause(150);
      return before !== 'null' && before === (await place());
    });
  };
  const sawText = (text) => waitUntil(`"${text}" on screen`, () => value(`document.body.innerText.includes(${JSON.stringify(text)})`));
  const chooseFormat = (wanted) =>
    app.run(`const box = document.querySelector('.composer-format select');
      box.value = '${wanted}';
      box.dispatchEvent(new Event('change', { bubbles: true }));`);
  const inEditor = async (script) => {
    await app.frame(await element('iframe.editor-frame'));
    try {
      return await app.run(script);
    } finally {
      await app.topFrame();
    }
  };
  const editorPictures = () =>
    inEditor(`return Array.from(document.querySelectorAll('#editor img')).map((img) => ({
      src: img.getAttribute('src'), cid: img.getAttribute('data-cid'), width: img.naturalWidth }))`);

  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => value(`document.querySelector('${compose}')?.disabled === false`), 30_000);
  // The first list is what ends start-up: the accounts, their folders and the
  // folder shown have all arrived, so none of them can change the composer.
  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  await clickOn(compose);
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await stillAt('.composer-tools button[aria-label="Attach files"]');

  // Two files; one removed.
  offer({ 'notes.txt': 'hello', 'report.pdf': Buffer.alloc(2048, 0x25) });
  await clickOn('.composer-tools button[aria-label="Attach files"]');
  await chipsAre('two chips', 2);
  const two = await chips();
  if (!two[0].text.includes('notes.txt') || !two[0].text.includes('5 B')) throw new Error(`chip 1: ${JSON.stringify(two[0])}`);
  if (!two[1].text.includes('report.pdf') || !two[1].text.includes('2 KB')) throw new Error(`chip 2: ${JSON.stringify(two[1])}`);
  if (two.some((chip) => chip.risky)) throw new Error('an ordinary file was marked risky');
  await clickOn('.composer-attachment button[aria-label="Remove notes.txt"]');
  await chipsAre('one chip', 1);
  if (!(await chips())[0].text.includes('report.pdf')) throw new Error('the wrong file was removed');

  // A risky file warns and is still attached.
  offer({ 'run.bat': 'echo hi' });
  await clickOn('.composer-tools button[aria-label="Attach files"]');
  await chipsAre('the risky file attached', 2);
  await sawText('run.bat is a type of file that some mail programs block or warn about');
  const marked = (await chips()).filter((chip) => chip.risky).map((chip) => chip.text);
  if (marked.length !== 1 || !marked[0].includes('run.bat')) throw new Error(`risky chips: ${JSON.stringify(marked)}`);

  // HTML: a pasted picture, in the frame, goes to Rust as raw bytes.
  await chooseFormat('html');
  await waitUntil('the editor frame', () => value(`Boolean(document.querySelector('iframe.editor-frame'))`));
  await waitUntil('the body in the editor', async () => {
    try {
      return (await inEditor(`return document.getElementById('editor')?.innerHTML ?? ''`)) !== '';
    } catch {
      return false;
    }
  });
  // A real click puts the caret in the editor, as it is for a person pasting.
  await app.run(`document.querySelector('iframe.editor-frame').scrollIntoView({ block: 'center' })`);
  await app.frame(await element('iframe.editor-frame'));
  await app.click(await element('#editor'));
  await app.topFrame();
  const paste = (size) => `
    const bytes = Uint8Array.from(atob('${PNG_BASE64}'), (ch) => ch.charCodeAt(0));
    const content = ${size} ? new Uint8Array(${size}).fill(0) : bytes;
    if (${size}) content.set(bytes);
    const clipboard = new DataTransfer();
    clipboard.items.add(new File([content], 'clip.png', { type: 'image/png' }));
    const editor = document.getElementById('editor');
    editor.focus();
    editor.dispatchEvent(new ClipboardEvent('paste', { clipboardData: clipboard, bubbles: true, cancelable: true }));`;
  await inEditor(paste(0));
  const shown = await waitUntil('the pasted picture in the editor', async () => {
    const pictures = await editorPictures();
    return pictures.length === 1 && pictures[0].width > 0 ? pictures : null;
  });
  if (!/^alcedo-mail:\/\/localhost\/cid\/[0-9a-f]{64}$/.test(shown[0].src) || !shown[0].cid?.endsWith('@alcedo.mail')) {
    throw new Error(`the picture in the editor: ${JSON.stringify(shown[0])}`);
  }
  if ((await chipCount()) !== 2) throw new Error('a picture shown in the body became a chip');

  // The body Rust holds names the picture as GNOME does, not by the page's address.
  await clickOn('.composer-tools button[aria-label="HTML source (Ctrl+Shift+H)"]');
  const source = await waitUntil('the source', () => value(`document.querySelector('.composer-source')?.value ?? ''`));
  if (!/src="alcedo-cid:\/\/[0-9a-f]{64}"/.test(source) || !source.includes('data-cid=') || source.includes('alcedo-mail:')) {
    throw new Error(`the body source: ${source}`);
  }
  await clickOn('.composer-tools button[aria-label="HTML source (Ctrl+Shift+H)"]');
  await waitUntil('the editor again', () => value(`Boolean(document.querySelector('iframe.editor-frame'))`));
  await waitUntil('the picture back in the editor', async () => (await editorPictures().catch(() => [])).length === 1);

  // Over the limit: the page does not send it.
  await inEditor(paste(11 * 1024 * 1024));
  await sawText('That image is too large to paste');
  if ((await editorPictures()).length !== 1) throw new Error('a picture over the limit was shown');

  // The Insert image button, with the dialog's answer.
  // Not the same bytes as the pasted one: the same picture twice travels once.
  offer({ 'photo.png': Buffer.concat([Buffer.from(PNG_BASE64, 'base64'), Buffer.from('photo')]) });
  await inEditor(`const editor = document.getElementById('editor');
    editor.focus();
    const range = document.createRange();
    range.selectNodeContents(editor);
    range.collapse(false);
    getSelection().removeAllRanges();
    getSelection().addRange(range);`);
  await clickOn('.composer-tools button[aria-label="Insert image"]');
  await waitUntil('a second picture', async () => (await editorPictures()).length === 2);

  // Leaving HTML turns the pictures into attachments.
  await chooseFormat('plain');
  await waitUntil('plain text or its question', async () => {
    if ((await value(`document.querySelector('.composer-format select')?.value`)) === 'plain') return true;
    if ((await value(`document.querySelector('.dialog h2')?.textContent ?? ''`)) === 'Switch to Plain Text?') {
      await clickOn('.dialog-buttons .destructive');
    }
    return false;
  });
  await chipsAre('the pictures as chips', 4);
  const names = (await chips()).map((chip) => chip.text);
  for (const wanted of ['image.png', 'photo.png']) {
    if (!names.some((text) => text.includes(wanted))) throw new Error(`no chip for ${wanted}: ${JSON.stringify(names)}`);
  }

  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
