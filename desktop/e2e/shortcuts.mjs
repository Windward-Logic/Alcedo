// The Keyboard tab, the shortcuts dialog and the Preferences search in the
// real app, on mock data (ALCEDO_MOCK=1 ... run-e2e.sh shortcuts.mjs).
// Nothing signs in and nothing is sent: the reply opened here is discarded.
//
// 1. Keyboard tab: Reply gets Ctrl+J. The row, the settings file, the reply
//    button's tooltip and the shortcuts dialog show it; Ctrl+J replies.
// 2. A key in use: Ctrl+J for Select All is refused with "That shortcut is
//    already used by Reply."; Escape leaves the question and nothing changes.
// 3. Restore Defaults asks; Restore gives Reply Ctrl+R again (row and file).
// 4. Search "font" finds the three font rows ("Appearance → Font size");
//    opening one shows the Appearance tab at that row. "zzz" finds nothing.
//
// Every wait is on what the page or the file shows.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
const settingsFile = join(configDir, 'settings-mock.json');

const PREFS = '.prefs-dialog';
const CONTROL = '';
const ESCAPE = '';

/** The settings file as the app last wrote it ({} before its first save). */
function stored() {
  try {
    return JSON.parse(readFileSync(settingsFile, 'utf8'));
  } catch {
    return {};
  }
}

const overrides = () => stored().keyboard_shortcut_overrides ?? [];

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  const clickOn = async (selector) => app.click(await waitUntil(selector, () => element(selector).catch(() => null)));
  const check = (what, ok, detail) => {
    if (!ok) throw new Error(`${what}: ${JSON.stringify(detail)}`);
  };
  /** Press `key` with Ctrl held (or alone) wherever the keyboard is. */
  const press = (key, { ctrl = false } = {}) => {
    const down = (value) => ({ type: 'keyDown', value });
    const up = (value) => ({ type: 'keyUp', value });
    const keys = ctrl ? [down(CONTROL), down(key), up(key), up(CONTROL)] : [down(key), up(key)];
    return app.request('POST', '/actions', {
      actions: [{ type: 'key', id: 'keyboard', actions: keys }],
    });
  };
  const isOpen = () => value(`Boolean(document.querySelector('${PREFS}'))`);
  const tabPath = (label) => `//*[contains(@class,"prefs-tabs")]//button[.//span[.="${label}"]]`;
  /** The tab `label`, once nothing lies over it (a toast can cover the foot). */
  const tab = async (label) => {
    const found = await byXpath(`the ${label} tab`, tabPath(label));
    await waitUntil(`the ${label} tab to be uncovered`, () =>
      value(`(() => {
        const target = document.evaluate('${tabPath(label)}', document, null, 9, null).singleNodeValue;
        const box = target.getBoundingClientRect();
        const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
        return top === target || target.contains(top);
      })()`),
    );
    return found;
  };
  const shownTab = () => value(`document.querySelector('${PREFS} .prefs-tab[aria-selected="true"]')?.textContent ?? ''`);
  const rowKey = (action) =>
    value(`document.querySelector('${PREFS} [data-shortcut-row="${action}"] .shortcut-label')?.textContent ?? ''`);
  const capture = () =>
    value(`(() => {
      const dialog = document.querySelector('.capture-dialog');
      return dialog ? { conflict: dialog.querySelector('.capture-conflict')?.textContent ?? null } : null;
    })()`);
  const openPreferences = async () => {
    await clickOn('button[aria-label="Main Menu"]');
    await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
    await waitUntil('the Preferences window', isOpen);
  };
  const closePreferences = async () => {
    await clickOn(`${PREFS} .round-close`);
    await waitUntil('the window to close', async () => !(await isOpen()));
  };
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  /** Opens "Set shortcut" for `action` and waits for it. */
  const askFor = async (action) => {
    await clickOn(`${PREFS} [data-shortcut-row="${action}"]`);
    await waitUntil('Set shortcut', async () => (await capture()) !== null);
  };

  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);

  // 1. Reply gets Ctrl+J.
  await openPreferences();
  await app.click(await tab('Keyboard'));
  await waitUntil('the Keyboard rows', async () => (await rowKey('win.mail-reply')) === 'Ctrl+R');
  check('the list key is shown too', (await rowKey('list.win.mail-reply')) === 'R', await rowKey('list.win.mail-reply'));
  await askFor('win.mail-reply');
  await press('j', { ctrl: true });
  await waitUntil('the row to show Ctrl+J', async () => (await rowKey('win.mail-reply')) === 'Ctrl+J');
  check('the question closed', (await capture()) === null, await capture());
  await waitUntil('the file to keep it', () => overrides().includes('win.mail-reply\u001f<Primary>j'));

  // 2. Ctrl+J for Select All is refused, and Escape leaves the question.
  await askFor('win.mail-select-all');
  await press('j', { ctrl: true });
  await waitUntil('the refusal', async () => (await capture())?.conflict === 'That shortcut is already used by Reply.');
  check('Select All keeps Ctrl+A', (await rowKey('win.mail-select-all')) === 'Ctrl+A', await rowKey('win.mail-select-all'));
  await press(ESCAPE);
  await waitUntil('the question to close', async () => (await capture()) === null);
  check('the window stays', await isOpen(), 'closed');
  check('nothing else saved', overrides().length === 1, overrides());
  await closePreferences();

  // Ctrl+J now replies; the reply button says so.
  const firstRow = '.row:not(.placeholder)';
  await clickOn(firstRow);
  await waitUntil('Reply to come on', () =>
    value(`[...document.querySelectorAll('[role=toolbar] button')].some((b) => b.textContent === 'Reply' && !b.disabled)`),
  );
  const replyTooltip = await value(
    `[...document.querySelectorAll('[role=toolbar] button')].find((b) => b.textContent === 'Reply')?.title ?? ''`,
  );
  check('the reply button names the new key', replyTooltip === 'Reply (Ctrl+J)', replyTooltip);
  await clickOn(firstRow);
  await press('j', { ctrl: true });
  await waitUntil('the reply from Ctrl+J', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await clickOn('.composer [aria-label="Discard Draft"]');
  await waitUntil('Discard draft?', () => value(`document.querySelector('.dialog h2')?.textContent === 'Discard draft?'`));
  await clickOn('.dialog-buttons .destructive');
  await waitUntil('the composer to close', () => value(`document.querySelector('.composer') === null`));

  // The shortcuts dialog shows the new key.
  await clickOn('button[aria-label="Main Menu"]');
  await app.click(await byXpath('Keyboard Shortcuts in the main menu', menuItem('Keyboard Shortcuts')));
  const replyCaps = () =>
    value(`(() => {
      const row = [...document.querySelectorAll('.shortcuts-dialog .shortcut-item')]
        .find((item) => item.querySelector('.row-title')?.textContent === 'Reply' && !item.querySelector('.row-detail'));
      return row ? [...row.querySelectorAll('kbd')].map((key) => key.textContent).join(' ') : null;
    })()`);
  await waitUntil('the shortcuts dialog', async () => (await replyCaps()) !== null);
  check('the dialog shows Ctrl J for Reply', (await replyCaps()) === 'Ctrl J', await replyCaps());
  const sections = await value(
    `[...document.querySelectorAll('.shortcuts-dialog .prefs-group-title')].map((t) => t.textContent).join('|')`,
  );
  check('the sections', sections === 'Mail|Go to|Compose|View', sections);
  await clickOn('.shortcuts-dialog .round-close');
  await waitUntil('the dialog to close', () => value(`document.querySelector('.shortcuts-dialog') === null`));

  // 3. Restore Defaults asks, then Reply has Ctrl+R again.
  await openPreferences();
  await waitUntil('the Keyboard tab again', async () => (await shownTab()) === 'Keyboard');
  await clickOn(`${PREFS} [data-restore-shortcuts]`);
  await waitUntil('the question', () =>
    value(`document.querySelector('${PREFS} [role=alertdialog] h2')?.textContent === 'Restore default shortcuts?'`),
  );
  check('nothing restored before the answer', overrides().length === 1, overrides());
  await clickOn(`${PREFS} [role=alertdialog] .destructive`);
  await waitUntil('Reply back on Ctrl+R', async () => (await rowKey('win.mail-reply')) === 'Ctrl+R');
  await waitUntil('the file to forget it', () => overrides().length === 0);

  // 4. Search "font": the three font rows; one opens the Appearance tab there.
  await clickOn(`${PREFS} .prefs-search-toggle`);
  await app.type(await element(`${PREFS} input[type="search"]`), 'font');
  const results = () =>
    value(`[...document.querySelectorAll('${PREFS} .prefs-search-results .action-row')]
      .map((row) => row.querySelector('.row-title').textContent + ' / ' + row.querySelector('.row-detail').textContent)`);
  await waitUntil('three results', async () => (await results()).length === 3);
  const found = await results();
  check(
    'the font rows',
    found.join('|') === 'Application / Appearance → Font size|Reader / Appearance → Font size|Editor / Appearance → Font size',
    found,
  );
  check('no tab bar while searching', (await value(`document.querySelector('${PREFS} .prefs-tabs') === null`)) === true, 'bar');
  await app.click(await byXpath('the Reader result', `//*[contains(@class,"prefs-search-results")]//button[.//*[.="Reader"]]`));
  await waitUntil('the Appearance tab', async () => (await shownTab()) === 'Appearance');
  await waitUntil('the keyboard at the Reader row', () =>
    value(`document.activeElement?.closest('.spin-row')?.querySelector('.row-title')?.textContent === 'Reader'`),
  );
  await clickOn(`${PREFS} .prefs-search-toggle`);
  await app.type(await element(`${PREFS} input[type="search"]`), 'zzz');
  await waitUntil('No Results Found', () =>
    value(`document.querySelector('${PREFS} .prefs-search-empty h3')?.textContent === 'No Results Found'`),
  );
  await closePreferences();
  console.log('shortcuts: ok');
} finally {
  await app.close();
}
