// A mail in a window of its own (task 7.8), in the real app on mock data.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh message-window.mjs.
//
// 1. Enter on a row opens its mail in a window of its own: label
//    message-<id>-<n>, the same reader, GNOME's toolbar, no list. Enter again
//    brings that window forward and opens no second one.
// 2. A double click opens another mail the same way.
// 3. A reaction sent from the window says "Sent reaction" in that window,
//    not in the main one.
// 4. Reply from the window opens a composer window (the main window shows no
//    composer).
// 5. Deleting the second mail in the main window closes its window.
// 6. With the main window closed, only the pop-outs are left and a toast still
//    shows in a message window.
// 7. "Manage snippets…" in the composer window builds the main window again
//    (label main, reused after its first window was destroyed), at Preferences
//    -> Composing, with the message windows still open.
//
// Nothing here sends mail or opens a program: the reaction goes to the mock
// engine and the clipboard, opener and network are not used.
import { existsSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const ENTER = '';
const DELETE = '';
const FIRST = 'Photos from the offsite';
const SECOND = 'Your weekly digest';

const [application] = process.argv.slice(2);
if (!process.env.ALCEDO_DESKTOP_CONFIG_DIR || !process.env.ALCEDO_E2E_CLOSE_MAIN) {
  throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR or ALCEDO_E2E_CLOSE_MAIN is not set');
}

const realDrafts = join(homedir(), '.local', 'share', 'alcedo', 'compose-drafts');
const listing = (dir) => {
  try {
    return readdirSync(dir).map((name) => `${name}:${statSync(join(dir, name)).mtimeMs}`).sort().join(',');
  } catch {
    return 'none';
  }
};
const realBefore = listing(realDrafts);

const app = await openApp(application);
const failures = [];
try {
  const value = (script) => app.run(`return ${script}`);
  const label = () => value('window.__TAURI_INTERNALS__.metadata.currentWebview.label');
  const toasts = () => value(`Array.from(document.querySelectorAll('.toast-text')).map((toast) => toast.textContent)`);
  const clickOn = (selector) =>
    waitUntil(`${selector} to take a click`, async () => {
      try {
        await app.click(await app.find('css selector', selector));
        return true;
      } catch (error) {
        if (!/no such element|not interactable|stale element/.test(error.message)) throw error;
        return false;
      }
    });
  const press = (key) =>
    app.request('POST', '/actions', {
      actions: [{ type: 'key', id: 'keyboard', actions: [{ type: 'keyDown', value: key }, { type: 'keyUp', value: key }] }],
    });
  const rowOf = (subject) => `(() => [...document.querySelectorAll('.row:not(.placeholder)')].find((row) => row.querySelector('.subject-line')?.textContent === ${JSON.stringify(subject)}))()`;
  // The list draws only the rows in view, and the demo's HTML samples push some mails
  // below it: each try that misses scrolls the list on by half a page (back to the top at the end).
  const scrollListOn = `(() => {
    const list = document.querySelector('.list-scroll');
    if (!list) return;
    const end = list.scrollHeight - list.clientHeight;
    list.scrollTop = list.scrollTop >= end ? 0 : Math.min(end, list.scrollTop + list.clientHeight / 2);
  })()`;
  const selectRow = async (subject) => {
    await waitUntil(
      `the row ${subject}`,
      () => value(`Boolean(${rowOf(subject)}) || (${scrollListOn}, false)`),
      30_000,
    );
    await app.run(`${rowOf(subject)}.click()`);
    await waitUntil(`${subject} selected`, () => value(`${rowOf(subject)}.classList.contains('selected')`));
  };
  const goTo = (handle) => app.request('POST', '/window', { handle });
  /** The handle of the window whose label starts with `prefix`, once it exists. */
  const windowLabelled = (prefix, known) =>
    waitUntil(`a ${prefix} window`, async () => {
      for (const handle of await app.windows()) {
        if (known.includes(handle)) continue;
        await goTo(handle);
        if ((await label()).startsWith(prefix)) return handle;
      }
      return null;
    }, 15_000);
  const windowCount = async () => (await app.windows()).length;

  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  const main = (await app.windows())[0];

  // 1. Enter opens the mail in a window of its own.
  await selectRow(FIRST);
  await press(ENTER);
  const first = await windowLabelled('message-', [main]);
  if (!/^message-\d+-\d+$/.test(await label())) failures.push(`the window is labelled ${await label()}`);
  await waitUntil('the mail in its window', async () => (await value(`document.querySelector('.reader-subject')?.textContent ?? null`)) === FIRST);
  const buttons = await value(`Array.from(document.querySelectorAll('.message-toolbar .bar-button')).map((button) => button.textContent)`);
  if (buttons.join('|') !== 'Compose|Reply|Reply All|Forward') failures.push(`the toolbar: ${JSON.stringify(buttons)}`);
  if (await value(`Boolean(document.querySelector('.message-list, .rail, .folder-pane'))`)) failures.push('the window shows the main window too');
  await waitUntil('the body', () => value(`Boolean(document.querySelector('.mail-frame'))`));
  console.log(JSON.stringify({ label: await label(), buttons }));
  await goTo(main);
  await press(ENTER);
  await pause(1500);
  if ((await windowCount()) !== 2) failures.push(`Enter twice made ${await windowCount()} windows`);

  // 2. A double click on another row.
  await goTo(main);
  await selectRow(SECOND);
  await app.run(`${rowOf(SECOND)}.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  const second = await windowLabelled('message-', [main, first]);
  await waitUntil('the second mail', async () => (await value(`document.querySelector('.reader-subject')?.textContent ?? null`)) === SECOND);

  // 3. A reaction says so in its own window.
  await goTo(first);
  await waitUntil('the reaction button', () => value(`Boolean(document.querySelector('.reaction-add:not([disabled])'))`));
  await clickOn('.reaction-add');
  await app.click(await waitUntil('Celebrate', () => app.find('xpath', "//button[@aria-label='Celebrate']").catch(() => null)));
  const sent = await waitUntil('the reaction toast in the window', async () => (await toasts()).find((text) => text.startsWith('Sent reaction')));
  if (!sent.includes('🎉')) failures.push(`the reaction toast was "${sent}"`);
  await goTo(main);
  if ((await toasts()).some((text) => text.startsWith('Sent reaction'))) failures.push('the main window shows the window toast');

  // 4. Reply from the window: a composer window, not the main one.
  await goTo(first);
  await app.click(await app.find('xpath', "//*[contains(@class,'message-toolbar')]//button[.//span='Reply']"));
  const composer = await windowLabelled('composer-', [main, first, second]);
  await waitUntil('the reply', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await goTo(main);
  if (await value(`Boolean(document.querySelector('.composer:not([hidden])'))`)) failures.push('the reply opened in the main window');

  // 5. Deleting the second mail in the main window closes its window.
  await selectRow(SECOND);
  await press(DELETE);
  await waitUntil('the second window to close', async () => (await windowCount()) === 3, 15_000).catch(() => {
    failures.push('the window of a deleted mail stayed open');
  });

  // 6. The main window closed: only the pop-outs are left, and a toast still shows.
  await goTo(main);
  // A WebDriver close only closes the page; this file closes the window.
  writeFileSync(process.env.ALCEDO_E2E_CLOSE_MAIN, '');
  await waitUntil('the close file to be taken', () => !existsSync(process.env.ALCEDO_E2E_CLOSE_MAIN));
  await pause(1500);
  const left = await app.windows();
  console.log(JSON.stringify({ afterClosingMain: left.length }));
  if (left.length !== 2 || left.includes(main)) failures.push(`after closing the main window: ${left.length} windows`);
  await goTo(first);
  await clickOn('.reaction-add');
  await app.click(await waitUntil('Thumbs up', () => app.find('xpath', "//button[@aria-label='Thumbs up']").catch(() => null)));
  await waitUntil('a toast with no main window', async () => (await toasts()).some((text) => text.startsWith('Sent reaction')), 15_000)
    .catch(() => failures.push('no toast in the message window while the main window was closed'));

  // 7. Manage snippets… from the composer window builds the main window again.
  await goTo(composer);
  await clickOn('.composer button[aria-label="Insert snippet"]');
  const manage = await waitUntil('Manage snippets… in the menu', () =>
    app.find('xpath', `//*[@role='menuitem'][normalize-space()='Manage snippets…']`).catch(() => null));
  await app.click(manage);
  const rebuilt = await waitUntil('the main window again', async () => {
    for (const handle of await app.windows()) {
      if (handle === first || handle === composer) continue;
      await goTo(handle);
      if ((await label()) === 'main') return handle;
    }
    return null;
  }, 20_000);
  const tab = await waitUntil('Preferences on a tab', () =>
    value(`document.querySelector('.prefs-dialog .prefs-tab[aria-selected="true"]')?.textContent ?? null`), 15_000);
  if (tab !== 'Composing') failures.push(`Manage snippets… opened Preferences on ${JSON.stringify(tab)}`);
  if (!(await value(`Boolean(document.querySelector('.row:not(.placeholder)'))`))) failures.push('the rebuilt main window shows no list');
  if ((await windowCount()) !== 3) failures.push(`after the rebuild: ${await windowCount()} windows`);
  await goTo(first);
  if (!(await value(`Boolean(document.querySelector('.reader-subject'))`))) failures.push('the message window lost its mail');
  console.log(JSON.stringify({ rebuilt: Boolean(rebuilt), tab }));
} catch (error) {
  failures.push(String(error.message ?? error));
} finally {
  await app.close();
}

const realAfter = listing(realDrafts);
if (realAfter !== realBefore) failures.push(`the user's own drafts folder changed: ${realBefore} -> ${realAfter}`);
console.log(failures.length ? `FAILED: ${failures.join('; ')}` : 'message-window: ok');
process.exit(failures.length ? 1 : 0);
