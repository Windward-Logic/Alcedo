// Folder work in the real app, on mock data: create a folder from the account
// heading's menu, rename it from its own menu (the saved "reopen this folder"
// follows the new name), delete it, and answer a date delete with the web
// view's own date field. Run with ALCEDO_MOCK=1 ... run-e2e.sh folders.mjs.
//
// Two limits of WebKitWebDriver shape this. It releases the right button as
// the left one, so its right-click also clicks (that folds an account, or
// switches the folder under the menu), so the right-click event is made in the
// page instead. And it types capitals as small letters.
import { readFile } from 'node:fs/promises';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ENTER = '';
const ACCOUNT = '.account[aria-label="Carol Yahoo"]';
const SETTINGS = `${process.env.ALCEDO_DESKTOP_CONFIG_DIR}/settings-mock.json`;

const app = await openApp(application);
try {
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const element = (selector) => app.find('css selector', selector);
  const folders = () =>
    app.run(`return [...document.querySelectorAll('${ACCOUNT} .folder-button .folder-name')].map((f) => f.textContent)`);
  const currentFolder = () => text(`${ACCOUNT} .folder-button[aria-current="true"] .folder-name`);
  const isCurrent = (name) => waitUntil(`${name} to be open`, async () => (await currentFolder()) === name);
  const folder = (name) => `//*[@aria-label="Carol Yahoo"]//button[.//*[@class="folder-name"][.="${name}"]]`;
  // The menu arrives from Rust a moment after the right-click.
  const menuItem = async (label) => {
    await waitUntil(`the menu item ${label}`, () =>
      app.run(`return [...document.querySelectorAll('.menu button')].some((b) => b.textContent === '${label}')`),
    );
    await app.click(await app.find('xpath', `//button[@role="menuitem"][.="${label}"]`));
  };
  /** Right-click what the XPath `at` finds. */
  const openMenuOn = (at) =>
    app.run(`
      const target = document.evaluate(${JSON.stringify(at)}, document, null, 9, null).singleNodeValue;
      target.scrollIntoView({ block: 'center' });
      const { x, y } = target.getBoundingClientRect();
      target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x + 40, clientY: y + 10 }));
      return 1;`);
  const savedPath = async () => {
    const saved = JSON.parse(await readFile(SETTINGS, 'utf8').catch(() => '{}'));
    return saved.last_folder?.path;
  };
  const isSaved = (path) => waitUntil(`${path} to be saved`, async () => (await savedPath()) === path);

  await waitUntil('the folders', async () => (await folders()).includes('Inbox'), 30_000);

  // Create, from the account heading.
  await openMenuOn(`//*[@aria-label="Carol Yahoo"]//button[contains(@class,"account-header")]`);
  await menuItem('New Folder…');
  await textIs('.folder-editor h2', 'New Folder');
  await app.type(await element('.folder-editor input'), `receipts${ENTER}`);
  await isCurrent('receipts');
  await isSaved('receipts');

  // Rename, from the folder itself.
  await openMenuOn(folder('receipts'));
  await menuItem('Rename…');
  await textIs('.folder-editor h2', 'Edit Folder');
  // The driver does not let go of Control after Ctrl+A, so select in the page.
  await app.run(`document.querySelector('.folder-editor input').select(); return 1;`);
  await app.type(await element('.folder-editor input'), `bills${ENTER}`);
  await isCurrent('bills');
  await isSaved('bills');
  if ((await folders()).includes('receipts')) throw new Error('the old name is still listed');

  // Delete: Cancel keeps it, the destructive button removes it.
  const askToDelete = async () => {
    await openMenuOn(folder('bills'));
    await menuItem('Delete…');
    await textIs('.dialog h2', 'Delete “bills”?');
  };
  await askToDelete();
  await app.click(await app.find('xpath', `//*[@role="alertdialog"]//button[.="Cancel"]`));
  await waitUntil('the question to close', async () => !(await text('.dialog h2')));
  if (!(await folders()).includes('bills')) throw new Error('Cancel removed the folder');
  await askToDelete();
  await app.click(await element('.dialog .destructive'));
  await waitUntil('the folder to go', async () => !(await folders()).includes('bills'));
  await isCurrent('Inbox');
  await isSaved('INBOX');

  // Delete all from a date: the field is the web view's own date control.
  await openMenuOn(folder('Inbox'));
  await menuItem('Delete All From Date…');
  const field = await waitUntil('the date field', () =>
    app.run(`const f = document.querySelector('.date-field'); return f && [f.type, f.value]`),
  );
  if (field[0] !== 'date' || !/^\d{4}-\d{2}-\d{2}$/.test(field[1])) {
    throw new Error(`no date field: ${JSON.stringify(field)}`);
  }
  await app.click(await element('.dialog .destructive'));
  await waitUntil('the finished toast', async () =>
    /Trash\.$/.test(await text('.toast-text')),
  );
  console.log(JSON.stringify({ result: 'PASSED', date: field[1] }));
} finally {
  await app.close();
}
