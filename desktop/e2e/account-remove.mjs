// "Remove Account" in the real app, on mock data (ALCEDO_MOCK=1 ...
// run-e2e.sh account-remove.mjs). No sign-in is started here.
//
// Carol's Inbox is on screen when her page is opened from the folder pane's
// "Account Settings…". Remove Account asks GNOME's question: Cancel leaves
// everything as it was, Remove takes her account away. Then her folders and
// her mail are gone, the window is back on its list without her, it says
// "Account removed", and the main window shows Everything.
//
// Every wait is on what the page shows, never on time.
import { readFile } from 'node:fs/promises';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);

const PREFS = '.prefs-dialog';
// The account's own row: the OpenPGP group has a destructive row too (Remove OpenPGP key).
const REMOVE_ROW = `${PREFS} .button-row.destructive.remove-account`;
const QUESTION = '.dialog[role="alertdialog"]';

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const accounts = () => value(`[...document.querySelectorAll('.account')].map((a) => a.getAttribute('aria-label'))`);
  const has = (selector) => value(`Boolean(document.querySelector('${selector}'))`);
  /** What lies on top of the middle of `selector`, once it is scrolled into
   * view; empty when it is the element itself. */
  const coveredBy = (selector) =>
    value(`(() => {
      const target = document.querySelector('${selector}');
      if (!target) return 'missing';
      target.scrollIntoView({ block: 'center' });
      const box = target.getBoundingClientRect();
      const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return top === target || target.contains(top) ? '' : String(top?.className || top?.tagName || 'nothing');
    })()`);
  /** Click `selector` once it is there and nothing lies over it. */
  const press = async (selector) => {
    await waitUntil(`${selector} to be uncovered`, async () => (await coveredBy(selector)) === '');
    await app.click(await element(selector));
  };
  const heroName = () => value(`document.querySelector('${PREFS} .account-hero-name')?.textContent ?? null`);
  const listRows = () =>
    value(`[...document.querySelectorAll('${PREFS} .action-row .row-title')].map((t) => t.textContent).join('|')`);
  const rowCount = async () => Number(await value(`document.querySelector('.message-list')?.getAttribute('aria-rowcount') ?? 'NaN'`));
  const statusFolder = () => value(`document.querySelector('.status-folder')?.textContent ?? null`);
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const questionButton = (label) => `//*[@role="alertdialog"]//button[.="${label}"]`;

  await waitUntil('the folders', async () => (await accounts()).length === 3, 30_000);
  // Everything (the three Inboxes) at the start.
  await waitUntil('Everything listed', async () => (await statusFolder()) === 'Everything' && (await rowCount()) > 0);
  const everything = await rowCount();

  // Carol's Inbox on screen.
  const carolInbox = '.account[aria-label="Carol Yahoo"] .folder-button.kind-inbox';
  await press(carolInbox);
  await waitUntil("Carol's Inbox", () => value(`document.querySelector('${carolInbox}')?.getAttribute('aria-current') === 'true'`));
  await waitUntil("Carol's Inbox listed", async () => (await statusFolder()) !== 'Everything' && (await rowCount()) > 0);
  const carols = await rowCount();

  // Her page, from "Account Settings…" on her account.
  const carolHeader = '.account[aria-label="Carol Yahoo"] .account-header';
  await app.rightClick(await element(carolHeader));
  await app.click(
    await waitUntil('Account Settings in the menu', () =>
      app.find('xpath', menuItem('Account Settings…')).catch(() => null),
    ),
  );
  await waitUntil("Carol's page", async () => (await heroName()) === 'Carol Yahoo');
  // The row is the page's last, after Save, in its own group.
  const rowText = await value(`document.querySelector('${REMOVE_ROW}')?.textContent ?? null`);
  if (rowText !== 'Remove Account') throw new Error(`the remove row reads ${rowText}`);
  const isLast = await value(`(() => {
    const groups = [...document.querySelectorAll('${PREFS} .prefs-page > .prefs-group')];
    return groups.at(-1)?.contains(document.querySelector('${REMOVE_ROW}')) &&
      groups.at(-2)?.querySelector('.button-row.suggested') !== null;
  })()`);
  if (!isLast) throw new Error('the remove row is not in the last group, after Save');

  // 1. Cancel: nothing goes.
  await press(REMOVE_ROW);
  await waitUntil('the question', async () => (await has(QUESTION)));
  const question = await value(`document.querySelector('${QUESTION}').textContent`);
  if (!question.includes('Remove account?') || !question.includes('Mail for carol@yahoo.com will be deleted from this computer.')) {
    throw new Error(`the question reads ${question}`);
  }
  await app.click(await app.find('xpath', questionButton('Cancel')));
  await waitUntil('the question to go', async () => !(await has(QUESTION)));
  if ((await heroName()) !== 'Carol Yahoo') throw new Error('the page left after Cancel');
  if (!(await accounts()).includes('Carol Yahoo')) throw new Error('Cancel removed the account');

  // 2. Remove: her account goes, with its folders and its mail.
  await press(REMOVE_ROW);
  await waitUntil('the question again', async () => (await has(QUESTION)));
  await app.click(await app.find('xpath', questionButton('Remove')));
  await waitUntil('her folders to go', async () => {
    const now = await accounts();
    return now.length === 2 && !now.includes('Carol Yahoo');
  });
  await waitUntil('the window back on its list without her', async () =>
    (await listRows()) === 'Alice Gmail|Bob Outlook|Add Account',
  );
  await waitUntil('the removed toast', async () =>
    (await value(`document.querySelector('${PREFS} .dialog-toast')?.textContent ?? ''`)) === 'Account removed',
  );

  await app.click(await element(`${PREFS} .round-close`));
  await waitUntil('the window closed', async () => !(await has(PREFS)));
  // Her Inbox was on screen: the main window went to Everything, without her mail.
  await waitUntil('Everything without her mail', async () =>
    (await statusFolder()) === 'Everything' && (await rowCount()) === everything - carols,
  );

  const opened = (await readFile(process.env.E2E_OPENED_LOG, 'utf8')).trim();
  if (opened) throw new Error(`something was opened: ${opened}`);
  console.log(JSON.stringify({ result: 'PASSED', accounts: await accounts() }));
} finally {
  await app.close();
}
