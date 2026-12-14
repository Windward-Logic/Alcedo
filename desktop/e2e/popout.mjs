// A message in a window of its own (task 3.10), in the real app on mock data.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh popout.mjs.
//
// 1. Start a message in the main window, then Open in New Window: a second
//    window shows it as it was, and the main window has its reader back.
// 2. Type the rest in the new window; meanwhile the main window opens another
//    mail, and the message in the window is left as it is.
// 3. In the new window, what it may not do is refused as in the main window:
//    no window or webview of its own making, no closing the main window, and a
//    link asks for a new window that never opens.
// 4. Send from the new window: it closes, the main window says it was sent,
//    and the message is in Sent.
// 5. A send from a window that fails (a recipient at fail.example, which the
//    mock server refuses; no send delay, so the window closes and comes back
//    at once): the message comes back in a window of its own, as it was.
//
// 6. Type in a window and press Send at once: the message that comes back
//    from a failed send holds every word typed.
//
// 7. "Manage snippets…" in the window's Snippets menu brings the main window
//    forward at Preferences → Composing (task 6.9b); the message stays in its
//    window.
//
// The user's own drafts folder is checked to be untouched.
import { readdirSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { openApp, waitUntil } from './webdriver.mjs';

const SIGNATURE = '-- \nAlice\nSent from Alcedo';
const START = ''.repeat(12) + '';
const NEWLINE = '';

const [application] = process.argv.slice(2);
if (!process.env.ALCEDO_DESKTOP_CONFIG_DIR) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');

const realDrafts = join(homedir(), '.local', 'share', 'alcedo', 'compose-drafts');
const listing = (dir) => {
  try {
    return readdirSync(dir).map((name) => `${name}:${statSync(join(dir, name)).mtimeMs}`).sort().join(',');
  } catch {
    return 'none';
  }
};
const realBefore = listing(realDrafts);

function helpers(app) {
  const value = (script) => app.run(`return ${script}`);
  const element = (selector) => app.find('css selector', selector);
  const clickOn = (selector) =>
    waitUntil(`${selector} to take a click`, async () => {
      try {
        await app.click(await element(selector));
        return true;
      } catch (error) {
        if (!/no such element|not interactable|stale element/.test(error.message)) throw error;
        return false;
      }
    });
  const field = (label) =>
    label === 'To'
      ? element('.composer input[aria-label="To"]')
      : app.find('xpath', `//section[contains(@class,'composer')]//label[span='${label}']/input`);
  const isComposing = () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`);
  const written = () =>
    value(`(() => {
      const composer = document.querySelector('.composer:not([hidden])');
      if (!composer) return null;
      const subject = [...composer.querySelectorAll('label')]
        .find((row) => row.querySelector('span').textContent === 'Subject').querySelector('input').value;
      const to = [...composer.querySelectorAll('.recipient-chip-name')].map((chip) => chip.textContent).join(', ');
      const body = composer.querySelector('textarea')?.value ?? '(html)';
      return [to, subject, body].join('|');
    })()`);
  const toasts = () => value(`Array.from(document.querySelectorAll('.toast-text')).map((toast) => toast.textContent)`);
  const listedSubjects = () =>
    value(`Array.from(document.querySelectorAll('.row:not(.placeholder) .subject-line')).map((row) => row.textContent)`);
  const readerSubject = () => value(`document.querySelector('.reader-subject')?.textContent ?? null`);
  /** What a Tauri command answered when this page asked for it. */
  const invoked = (command, args) =>
    app.run(`return window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})
      .then(() => 'allowed', (error) => 'refused: ' + String(error))`);
  return { value, element, clickOn, field, isComposing, written, toasts, listedSubjects, readerSubject, invoked };
}

const app = await openApp(application);
const failures = [];
try {
  const h = helpers(app);
  await waitUntil('Compose to come on', () => h.value(`document.querySelector('.rail-button[aria-label="Compose"]')?.disabled === false`), 30_000);
  await waitUntil('the first list', () => h.value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  const main = await app.request('GET', '/window');

  // 1. Start here, then move it to a window of its own.
  await h.clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', () => h.isComposing());
  await app.type(await h.field('Subject'), 'Lunch');
  await h.clickOn('.composer button[aria-label="Open in New Window"]');
  const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await waitUntil('the main window to give the message up', async () => !(await h.isComposing()));
  if ((await app.windows()).length !== 2) failures.push(`windows: ${(await app.windows()).length}`);

  await app.request('POST', '/window', { handle: own });
  await waitUntil('the message in its window', () => h.isComposing(), 15_000);
  const label = await h.value(`window.__TAURI_INTERNALS__.metadata.currentWebview.label`);
  if (!/^composer-\d+-\d+$/.test(label)) failures.push(`the window is labelled ${label}`);
  const moved = await h.written();
  if (moved !== `|Lunch|${SIGNATURE}`) failures.push(`the window shows ${JSON.stringify(moved)}`);
  if (await h.value(`Boolean(document.querySelector('.composer button[aria-label="Open in New Window"]'))`)) {
    failures.push('a window of its own offers another');
  }
  if (await h.value(`Boolean(document.querySelector('.message-list, .rail'))`)) failures.push('the window shows the main window too');

  // 2. Type the rest there, while the main window reads another mail.
  await app.type(await h.field('To'), 'pat@example.com');
  await app.type(await h.element('textarea[aria-label="Message body"]'), `${START}See you at noon.${NEWLINE}`);
  await app.request('POST', '/window', { handle: main });
  await h.clickOn('.row[aria-rowindex="2"]');
  await waitUntil('the reader', async () => (await h.readerSubject()) !== null);
  if (await h.isComposing()) failures.push('the main window shows a composer again');
  await app.request('POST', '/window', { handle: own });
  const typed = await h.written();
  if (typed !== `pat@example.com|Lunch|See you at noon.\n${SIGNATURE}`) failures.push(`the window lost what was typed: ${JSON.stringify(typed)}`);

  // 3. No more rights than the main window.
  const made = await h.invoked('plugin:webview|create_webview_window', {
    options: { label: 'composer-999', url: 'index.html', title: 'x' },
  });
  if (!made.startsWith('refused')) failures.push(`a webview could be made: ${made}`);
  const opened = await h.invoked('plugin:window|create', { options: { label: 'composer-998', title: 'x' } });
  if (!opened.startsWith('refused')) failures.push(`a window could be made: ${opened}`);
  const closed = await h.invoked('plugin:window|destroy', { label: 'main' });
  if (!closed.startsWith('refused')) failures.push(`the main window could be closed: ${closed}`);
  await h.value(`(window.open('https://example.com/from-the-window'), true)`);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  if ((await app.windows()).length !== 2) failures.push(`a link opened a window: ${(await app.windows()).length} windows`);
  console.log(JSON.stringify({ label, made, opened, closed }));

  // 4. Send from the window.
  await h.clickOn('.composer-send');
  await waitUntil('the window to close', async () => (await app.windows()).length === 1, 15_000);
  await app.request('POST', '/window', { handle: main });
  await waitUntil('the main window to say it was sent', async () =>
    (await h.toasts()).some((text) => text.startsWith('Message sent from alice@gmail.com')), 20_000);
  if (await h.isComposing()) failures.push('the sent message came back');
  await h.clickOn('.account[aria-label="Alice Gmail"] .folder-button.kind-sent');
  await waitUntil('the message in Sent', async () => (await h.listedSubjects()).includes('Lunch'));

  // 5. A failed send from a window comes back in one.
  await h.clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', () => h.isComposing());
  await app.type(await h.field('To'), 'pat@fail.example');
  await app.type(await h.field('Subject'), 'Plan');
  await h.clickOn('.composer button[aria-label="Open in New Window"]');
  const failing = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await app.request('POST', '/window', { handle: failing });
  await waitUntil('the message in its window', () => h.isComposing(), 15_000);
  await h.clickOn('.composer-send');
  await app.request('POST', '/window', { handle: main });
  await waitUntil('the main window to say why', async () =>
    (await h.toasts()).some((text) => text.startsWith('Send failed')), 20_000);
  // Rust closed the window and opened one again; let both land first.
  await new Promise((resolve) => setTimeout(resolve, 1500));
  const back = (await app.windows()).filter((handle) => handle !== main);
  if (back.length !== 1) {
    failures.push(`after the failed send: ${back.length} windows besides the main one`);
  } else {
    await app.request('POST', '/window', { handle: back[0] });
    const again = await waitUntil('the message back in its window', () => h.written(), 15_000);
    if (again !== `pat@fail.example|Plan|${SIGNATURE}`) failures.push(`the failed message came back as ${JSON.stringify(again)}`);
    await app.request('POST', '/window', { handle: main });
  }
  if (await h.isComposing()) failures.push('the failed message took the main window');

  // 6. Type in the window and press Send at once, before the body's pause is
  // over: the send fails again (the same recipient), and the message that comes
  // back holds every word, so Rust had the whole text when it was sent.
  const second = (await app.windows()).filter((handle) => handle !== main);
  if (second.length === 1) {
    await app.request('POST', '/window', { handle: second[0] });
    await waitUntil('the message in its window', () => h.isComposing(), 15_000);
    await app.type(await h.element('textarea[aria-label="Message body"]'), `${START}Be there at noon sharp.${NEWLINE}`);
    await h.clickOn('.composer-send');
    const wanted = `pat@fail.example|Plan|Be there at noon sharp.\n${SIGNATURE}`;
    const whole = await waitUntil('the message back with all that was typed', async () => {
      const handles = (await app.windows()).filter((handle) => handle !== main && handle !== second[0]);
      if (handles.length !== 1) return null;
      await app.request('POST', '/window', { handle: handles[0] });
      const shown = await h.written();
      return shown === wanted ? shown : null;
    }, 20_000).catch(() => null);
    if (whole === null) failures.push('the text typed just before Send was not all in the message that came back');
  }

  // 7. Manage snippets… from a window of its own.
  let own7 = (await app.windows()).find((handle) => handle !== main);
  if (!own7) {
    await app.request('POST', '/window', { handle: main });
    await h.clickOn('.rail-button[aria-label="Compose"]');
    await waitUntil('the composer', () => h.isComposing());
    await h.clickOn('.composer button[aria-label="Open in New Window"]');
    own7 = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  }
  await app.request('POST', '/window', { handle: own7 });
  await waitUntil('the message in its window', () => h.isComposing(), 15_000);
  await h.clickOn('.composer button[aria-label="Insert snippet"]');
  const manage = await waitUntil('Manage snippets… in the menu', () =>
    app.find('xpath', `//*[@role='menuitem'][normalize-space()='Manage snippets…']`).catch(() => null));
  await app.click(manage);
  await app.request('POST', '/window', { handle: main });
  const tab = await waitUntil('Preferences on a tab', async () =>
    h.value(`document.querySelector('.prefs-dialog .prefs-tab[aria-selected="true"]')?.textContent ?? null`), 15_000);
  if (tab !== 'Composing') failures.push(`Manage snippets… opened Preferences on ${JSON.stringify(tab)}`);
  if ((await h.value('document.visibilityState')) !== 'visible') failures.push('the main window is not shown');
  await app.request('POST', '/window', { handle: own7 });
  if (!(await h.isComposing())) failures.push('the message left its window');
  if (await h.value(`Boolean(document.querySelector('.prefs-dialog'))`)) failures.push('Preferences opened in the pop-out');
} finally {
  await app.close();
}

const realAfter = listing(realDrafts);
if (realAfter !== realBefore) failures.push(`the user's own drafts folder changed: ${realBefore} -> ${realAfter}`);
console.log(failures.length ? `FAILED: ${failures.join('; ')}` : 'popout: ok');
process.exit(failures.length ? 1 : 0);
