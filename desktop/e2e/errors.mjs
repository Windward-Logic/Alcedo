// Engine errors and the activity log in the real app, on mock data whose server
// refuses every sync. Run with
// ALCEDO_MOCK=sync-error ... run-e2e.sh errors.mjs.
//
// An error shows as a toast that goes away by itself (it used to stay in a
// banner until the next error), can be closed by hand, and is written to the
// activity log with the other things that happened; the log's filter is kept
// in the settings file and Clear asks first.
import { readFile } from 'node:fs/promises';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const F5 = '';
const ERROR_TEXT = 'imap: SELECT failed';
const SETTINGS = `${process.env.ALCEDO_DESKTOP_CONFIG_DIR}/settings-mock.json`;

const app = await openApp(application);
try {
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const count = (selector) => app.run(`return document.querySelectorAll('${selector}').length`);
  const texts = (selector) =>
    app.run(`return [...document.querySelectorAll('${selector}')].map((e) => e.textContent)`);
  const clickOn = async (selector) => app.click(await app.find('css selector', selector));
  const gone = (selector, ms = 15_000) =>
    waitUntil(`${selector} to go away`, async () => (await count(selector)) === 0, ms);
  const filterBox = async (label) =>
    app.find('xpath', `//label[@class="activity-filter"][normalize-space(.)="${label}"]//input`);
  const savedFilter = async () => {
    const saved = JSON.parse(await readFile(SETTINGS, 'utf8').catch(() => '{}'));
    return saved.activity_log_filter;
  };

  await waitUntil('the list', async () => (await count('.row:not(.placeholder)')) > 0, 30_000);
  // One account, so one error: Everything would ask all three.
  await clickOn('.account[aria-label="Alice Gmail"] .folder-button.kind-inbox');
  await waitUntil('the inbox to open', async () => (await count('.folder-button[aria-current="true"]')) > 0);

  // The error is a toast, not a banner, and it goes away on its own.
  await app.type(await app.find('css selector', '.list-scroll'), F5);
  await waitUntil('the error toast', async () => (await text('.toast-text')).includes(ERROR_TEXT));
  const shown = await text('.toast-text');
  if (!shown.includes('@')) throw new Error(`the toast does not name the account: ${shown}`);
  if ((await count('.banner.error')) !== 0) throw new Error('the error also shows as a banner');
  await gone('.toast');

  // Closing it by hand.
  await app.type(await app.find('css selector', '.list-scroll'), F5);
  await waitUntil('the second error toast', async () => (await count('.toast')) === 1);
  await clickOn('.toast-close');
  await gone('.toast', 2_000);

  // The log: the same error, and what the sync said around it.
  await clickOn('.status-activity');
  await waitUntil('the activity dialog', async () => (await count('.activity')) === 1);
  const titles = await texts('.activity-row-title');
  if (!titles.some((title) => title.includes(ERROR_TEXT))) throw new Error(`no error in the log: ${titles}`);
  if ((await count('.activity-row.failure')) < 2) throw new Error('two failures were expected');
  if ((await count('.activity-filter input:checked')) !== 5) throw new Error('every filter should be on at first');

  // Turning off Sync and Failures leaves nothing to show, and is remembered.
  await app.click(await filterBox('Sync'));
  await app.click(await filterBox('Failures'));
  await waitUntil('the filtered-empty page', async () => (await count('.activity-empty')) === 1);
  await waitUntil('the filter to be saved', async () => (await savedFilter()) === (63 & ~2 & ~32));
  await app.click(await filterBox('Sync'));
  await app.click(await filterBox('Failures'));
  await waitUntil('the rows to come back', async () => (await count('.activity-row')) > 0);

  // Clear asks first; Cancel keeps everything.
  await clickOn('.activity-clear');
  await waitUntil('the question', async () => (await count('.dialog[role="alertdialog"]')) === 1);
  await clickOn('.dialog-buttons button:not(.destructive)');
  await gone('.dialog[role="alertdialog"]', 2_000);
  if ((await count('.activity-row')) === 0) throw new Error('Cancel cleared the log');
  await clickOn('.activity-clear');
  await waitUntil('the question again', async () => (await count('.dialog[role="alertdialog"]')) === 1);
  await clickOn('.dialog-buttons button.destructive');
  await waitUntil('the empty log', async () => (await count('.activity-empty')) === 1);

  // Clear left the focus on the page (the button is disabled now); Escape still closes.
  await app.type(await app.find('css selector', 'body'), '\ue00c');
  await gone('.activity', 2_000);
  console.log('errors.mjs passed');
} finally {
  await app.close();
}
