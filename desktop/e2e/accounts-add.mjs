// The add-account dialog in the real app, on mock data (ALCEDO_MOCK=1 ...
// run-e2e.sh accounts-add.mjs). Every sign-in here is the demo's fake flow:
// under ALCEDO_MOCK the bridge gets `FakeSignIn` and may open no browser
// (`sign_in::sign_in_setup`), and run-e2e.sh puts stubs in place of xdg-open
// and gio; the end checks that nothing was opened.
//
// A password account is added (it appears in the folder pane), a login the
// mock server refuses shows GNOME's message (the account is in the folder
// pane with no folders), a Microsoft account is added through the fake flow,
// a sign-in that waits for the browser is cancelled, and a refused browser
// sign-in is shown in the dialog.
//
// WebKitWebDriver types capitals as small letters, so every address and
// password here is in small letters.
import { readFile } from 'node:fs/promises';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const DIALOG = '.add-account-dialog';

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const accounts = () => value(`[...document.querySelectorAll('.account')].map((a) => a.getAttribute('aria-label'))`);
  const foldersOf = (label) =>
    value(`[...document.querySelectorAll('.account[aria-label="${label}"] .folder-name')].map((f) => f.textContent)`);
  // "Account:Folder" of the folder shown, or "" (Everything).
  const selectedFolder = () =>
    value(`(() => { const f = document.querySelector('.account .folder.selected'); return f ? f.closest('.account').getAttribute('aria-label') + ':' + f.querySelector('.folder-name').textContent : ''; })()`);
  const dialogOpen = () => value(`Boolean(document.querySelector('${DIALOG}'))`);
  const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`);
  const dialogToast = () => value(`document.querySelector('${DIALOG} .dialog-toast')?.textContent ?? ''`);
  const field = (title) =>
    `//*[contains(@class,"add-account-dialog")]//label[.//*[contains(@class,"entry-title")][.="${title}"]]//input`;
  const typeInto = async (title, text) => {
    const input = await waitUntil(`the ${title} field`, () => app.find('xpath', field(title)).catch(() => null));
    await app.type(input, text);
  };
  const addEnabled = () => value(`document.querySelector('${DIALOG} .pill.suggested')?.disabled === false`);
  const pressAdd = async () => {
    await waitUntil('Add to be enabled', addEnabled);
    await app.click(await element(`${DIALOG} .pill.suggested`));
  };
  const openFromPane = async () => {
    await app.click(await element('.add-account'));
    await waitUntil('the dialog', dialogOpen);
  };
  const closed = () => waitUntil('the dialog to close', async () => !(await dialogOpen()));
  const pickProvider = async (label) => {
    await app.click(await element(`${DIALOG} .choice-row .choice-button`));
    await waitUntil('the provider list in place', () =>
      value(`document.querySelector('.choice-popover')?.style.visibility === ''`),
    );
    await app.click(await app.find('xpath', `//*[@role="listbox"]//button[.="${label}"]`));
    await waitUntil(`${label} to be chosen`, async () =>
      (await value(`document.querySelector('${DIALOG} .choice-value')?.textContent`)) === label,
    );
  };

  await waitUntil('the folders', async () => (await accounts()).length === 3, 30_000);

  // 1. A password account, from the main menu. The address has no preset,
  // so the server rows open at the "@" and are typed by hand.
  await app.click(await element('.folder-pane-header button[aria-label="Main Menu"], button[aria-label="Main Menu"]'));
  await waitUntil('the main menu', () => value(`[...document.querySelectorAll('.menu button')].some((b) => b.textContent === 'Add Account…')`));
  await app.click(await app.find('xpath', '//button[@role="menuitem"][.="Add Account…"]'));
  await waitUntil('the dialog', dialogOpen);
  await typeInto('Email', 'sam@mail.example');
  await typeInto('Password', 'hunter2');
  await waitUntil('the server rows', () => value(`Boolean(document.evaluate('${field('IMAP host')}', document, null, 9, null).singleNodeValue)`));
  await typeInto('IMAP host', 'imap.mail.example');
  await typeInto('SMTP host', 'smtp.mail.example');
  await pressAdd();
  await closed();
  await waitUntil('the new account in the folder pane', async () => (await foldersOf('Sam')).includes('Inbox'));
  await waitUntil('the added toast', async () => (await toasts()).includes('sam@mail.example added'));
  // "Open inbox" on that toast shows the new account's Inbox, as in GNOME,
  // and the toast goes with its button. Nothing of Sam's is shown before.
  if ((await selectedFolder()) === 'Sam:Inbox') throw new Error("Sam's Inbox was shown before the button");
  const openInbox = await app.find('xpath', '//*[contains(@class,"toast")][.//*[contains(@class,"toast-text")][.="sam@mail.example added"]]//button[.="Open inbox"]');
  await app.click(openInbox);
  await waitUntil("Sam's Inbox shown", async () => (await selectedFolder()) === 'Sam:Inbox');
  await waitUntil('the added toast to go', async () => !(await toasts()).includes('sam@mail.example added'));

  // 2. A login the server refuses: the account is kept and must sign in
  // again, with GNOME's toast and the sign-in notice.
  await openFromPane();
  await typeInto('Email', 'ada@mail.example');
  await typeInto('Password', 'wrong-password');
  await waitUntil('the server rows', () => value(`Boolean(document.evaluate('${field('IMAP host')}', document, null, 9, null).singleNodeValue)`));
  await typeInto('IMAP host', 'imap.mail.example');
  await typeInto('SMTP host', 'smtp.mail.example');
  await pressAdd();
  await closed();
  await waitUntil('the refused login toast', async () =>
    (await toasts()).includes('ada@mail.example is offline — reconnect required'),
  );
  await waitUntil('the sign-in banner', async () =>
    (await value(`document.querySelector('.auth-banner .auth-banner-title')?.textContent ?? ''`)) ===
    'Ada is offline. Sign in again to reconnect.',
  );
  // GNOME lists her in the folder pane too, with no folders.
  await waitUntil('Ada in the folder pane', async () => (await accounts()).includes('Ada'));
  if ((await foldersOf('Ada')).length !== 0) throw new Error(`Ada has folders: ${await foldersOf('Ada')}`);

  // 3. Microsoft through the fake browser sign-in: the address picks it.
  await openFromPane();
  await typeInto('Email', 'kim@outlook.com');
  await waitUntil('Microsoft from the address', async () =>
    (await value(`document.querySelector('${DIALOG} .choice-value')?.textContent`)) === 'Microsoft 365 / Outlook',
  );
  if (await value(`Boolean(document.evaluate('${field('Password')}', document, null, 9, null).singleNodeValue)`)) {
    throw new Error('a browser sign-in shows a password row');
  }
  await pressAdd();
  await closed();
  await waitUntil('the Microsoft account in the folder pane', async () => (await foldersOf('Kim')).includes('Inbox'));

  // 4. A sign-in that waits for the browser, cancelled: the dialog goes and
  // no account comes.
  await openFromPane();
  await typeInto('Email', 'waits-for-browser@example.com');
  await pickProvider('Microsoft 365 / Outlook');
  await pressAdd();
  await waitUntil('the spinner', () => value(`Boolean(document.querySelector('${DIALOG} [role="progressbar"]'))`));
  await waitUntil('the opening toast', async () => (await dialogToast()) === 'Opening browser for sign-in…');
  if (await addEnabled()) throw new Error('Add stays enabled while the browser is waited for');
  await app.click(await app.find('xpath', `//*[contains(@class,"add-account-dialog")]//button[.="Cancel"]`));
  await closed();

  // 5. A browser sign-in the provider refuses: the dialog says why and stays.
  await openFromPane();
  await typeInto('Email', 'refused-sign-in@example.com');
  await pickProvider('Microsoft 365 / Outlook');
  await pressAdd();
  await waitUntil('the refusal in the dialog', async () => (await dialogToast()) === 'auth: oauth error: access_denied');
  await waitUntil('Add again', addEnabled);
  await app.run(
    `document.querySelector('${DIALOG}').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); return 1;`,
  );
  await closed();

  // A check before the browser: another provider's address marks the
  // Provider row, and the same refusal twice shows twice.
  await openFromPane();
  await typeInto('Email', 'lee@gmail.com');
  await pickProvider('Microsoft 365 / Outlook');
  await pressAdd();
  await waitUntil('the provider refusal', async () => (await dialogToast()) === 'This address uses Google OAuth');
  await waitUntil('the Provider row marked', () => value(`Boolean(document.querySelector('${DIALOG} .choice-row.error'))`));
  // Mark the toast now showing; a toast without the mark is a new one. Only
  // strings and booleans come back from the page, never an element.
  await app.run(`document.querySelector('${DIALOG} .dialog-toast').dataset.e2eSeen = '1'; return 1;`);
  await pressAdd();
  await waitUntil('the same refusal shown again', async () =>
    value(`(() => { const t = document.querySelector('${DIALOG} .dialog-toast'); return Boolean(t) && !t.dataset.e2eSeen && t.textContent === 'This address uses Google OAuth'; })()`),
  );
  await app.click(await app.find('xpath', `//*[contains(@class,"add-account-dialog")]//button[.="Cancel"]`));
  await closed();

  // Neither cancelled nor refused sign-ins added an account; nothing was
  // ever opened in a browser.
  const listed = await accounts();
  for (const label of ['Waits-for-browser', 'Refused-sign-in', 'Lee']) {
    if (listed.some((name) => name.toLowerCase().startsWith(label.toLowerCase()))) {
      throw new Error(`${label} was added: ${listed}`);
    }
  }
  const opened = (await readFile(process.env.E2E_OPENED_LOG, 'utf8')).trim();
  if (opened) throw new Error(`something was opened: ${opened}`);
  console.log(JSON.stringify({ result: 'PASSED', accounts: listed }));
} finally {
  await app.close();
}
