// The sign-in banner in the real app, on the demo where two accounts must
// sign in again (ALCEDO_MOCK=auth-required ... run-e2e.sh auth-banner.mjs):
// Bob (Microsoft, the browser) and Carol (a password). Every sign-in here is
// the demo's fake flow: under ALCEDO_MOCK the bridge gets `FakeSignIn` and may
// open no browser (`sign_in::sign_in_setup`), and run-e2e.sh puts stubs in
// place of xdg-open and gio; the end checks that nothing was opened.
//
// GNOME's rule for several accounts: one banner names them all, and its one
// button acts on the chosen account (Everything keeps the last folder's)
// when it must sign in, else the first. Bob signs
// in again through the fake flow and the banner then names Carol alone; a new
// password on her page (opened by the banner, at the password) clears it.
//
// Sign-ins in different places do not block each other (Phase 4 review
// finding 2): while the banner's sign-in waits, Add Account with Microsoft
// starts its own, and its Cancel stops only its own. The fake flow signs in
// at once, so the check holds it with the file run-e2e.sh names in
// ALCEDO_E2E_SIGN_IN_HOLD (debug builds on mock data only) and lets it go by
// deleting the file.
//
// Every wait is on what the page shows, never on time.
import { readFile, rm, writeFile } from 'node:fs/promises';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);

const BANNER = '.auth-banner';
const PREFS = '.prefs-dialog';
const DIALOG = '.add-account-dialog';
const HOLD = process.env.ALCEDO_E2E_SIGN_IN_HOLD;
if (!HOLD) throw new Error('run it through run-e2e.sh, which names the sign-in hold');
const MASK = '********';
const END = '';
const BACKSPACE = '';

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const accounts = () => value(`[...document.querySelectorAll('.account')].map((a) => a.getAttribute('aria-label'))`);
  const title = () => value(`document.querySelector('${BANNER} .auth-banner-title')?.textContent ?? null`);
  const button = () => value(`document.querySelector('${BANNER} button')?.textContent ?? null`);
  const warned = () =>
    value(`[...document.querySelectorAll('.account')].filter((a) => a.querySelector('.account-warning')).map((a) => a.getAttribute('aria-label')).join('|')`);
  const statusFolder = () => value(`document.querySelector('.status-folder')?.textContent ?? null`);
  const passwordField = `//*[contains(@class,"prefs-dialog")]//label[.//*[contains(@class,"entry-title")][.="Password"]]//input`;
  const passwordValue = () =>
    value(`document.evaluate('${passwordField}', document, null, 9, null).singleNodeValue?.value ?? null`);
  const passwordHasFocus = () =>
    value(`document.activeElement === document.evaluate('${passwordField}', document, null, 9, null).singleNodeValue`);
  /** Whether the password field lies inside the visible part of the page. */
  const passwordInView = () =>
    value(`(() => {
      const input = document.evaluate('${passwordField}', document, null, 9, null).singleNodeValue;
      const page = document.querySelector('${PREFS}').getBoundingClientRect();
      const box = input.getBoundingClientRect();
      return box.top >= page.top && box.bottom <= page.bottom;
    })()`);
  const saveEnabled = () => value(`document.querySelector('${PREFS} .button-row.suggested')?.disabled === false`);
  const bannerWaits = () => value(`document.querySelector('${BANNER} button')?.getAttribute('aria-busy') === 'true'`);
  const dialogOpen = () => value(`Boolean(document.querySelector('${DIALOG}'))`);
  const dialogWaits = () => value(`Boolean(document.querySelector('${DIALOG} [role="progressbar"]'))`);
  const dialogToast = () => value(`document.querySelector('${DIALOG} .dialog-toast')?.textContent ?? ''`);
  const foldersOf = (label) =>
    value(`[...document.querySelectorAll('.account[aria-label="${label}"] .folder-name')].map((f) => f.textContent)`);
  const emailField = `//*[contains(@class,"add-account-dialog")]//label[.//*[contains(@class,"entry-title")][.="Email"]]//input`;
  /** What lies on top of the middle of `selector`, once it is scrolled into
   * view; empty when it is the element itself. */
  const coveredBy = (selector) =>
    value(`(() => {
      const target = document.querySelector('${selector}');
      target.scrollIntoView({ block: 'center' });
      const box = target.getBoundingClientRect();
      const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return top === target || target.contains(top) ? '' : String(top?.className || top?.tagName || 'nothing');
    })()`);
  /** Click `selector` once nothing lies over it (the sign-in toasts sit at
   * the bottom of the small window for a few seconds). */
  const press = async (selector) => {
    await waitUntil(`${selector} to be uncovered`, async () => (await coveredBy(selector)) === '');
    await app.click(await element(selector));
  };

  await waitUntil('the folders', async () => (await accounts()).length === 3, 30_000);

  // 1. Both accounts in one banner; the button acts on the first, Bob.
  await waitUntil('the banner naming both', async () =>
    (await title()) === 'Bob Outlook and Carol Yahoo are offline. Sign in again to reconnect.',
  );
  if ((await button()) !== 'Sign in to Bob Outlook') throw new Error(`the button reads ${await button()}`);
  if ((await warned()) !== 'Bob Outlook|Carol Yahoo') throw new Error(`warning marks on ${await warned()}`);

  // With Carol's folder chosen, the button acts on her, and still does on
  // Everything (GNOME keeps the chosen account). With Alice's folder (she is
  // fine), on the first again: Bob.
  await press('.account[aria-label="Carol Yahoo"] .folder-button.kind-inbox');
  await waitUntil('the button for Carol', async () => (await button()) === 'Fix Carol Yahoo');
  await press('.everything');
  await waitUntil('Everything', async () => (await statusFolder()) === 'Everything');
  if ((await button()) !== 'Fix Carol Yahoo') throw new Error(`on Everything the button reads ${await button()}`);
  await press('.account[aria-label="Alice Gmail"] .folder-button.kind-inbox');
  await waitUntil('the button for Bob again', async () => (await button()) === 'Sign in to Bob Outlook');

  /** Add Account from the folder pane, Microsoft by the address: the dialog's
   * own sign-in starts and waits (held). */
  const addWithMicrosoft = async (email) => {
    await press('.add-account');
    await waitUntil('the add-account dialog', dialogOpen);
    const input = await waitUntil('the Email field', () => app.find('xpath', emailField).catch(() => null));
    await app.type(input, email);
    await waitUntil('Microsoft from the address', async () =>
      (await value(`document.querySelector('${DIALOG} .choice-value')?.textContent`)) === 'Microsoft 365 / Outlook',
    );
    await waitUntil('Add to be enabled', () => value(`document.querySelector('${DIALOG} .pill.suggested')?.disabled === false`));
    await app.click(await element(`${DIALOG} .pill.suggested`));
    await waitUntil("the dialog's own sign-in waiting", dialogWaits);
    await waitUntil('the opening toast', async () => (await dialogToast()) === 'Opening browser for sign-in…');
  };

  // 2. Bob signs in again in the (fake) browser, held: the banner waits.
  await writeFile(HOLD, '');
  await press(`${BANNER} button`);
  await waitUntil("the banner's sign-in waiting", bannerWaits);
  // Add Account with Microsoft starts its own beside it (it was refused
  // without a word before); its Cancel stops only its own.
  await addWithMicrosoft('kim@outlook.com');
  if (!(await bannerWaits())) throw new Error("the dialog's sign-in stopped the banner's");
  await app.click(await app.find('xpath', `//*[contains(@class,"add-account-dialog")]//button[.="Cancel"]`));
  await waitUntil('the dialog closed', async () => !(await dialogOpen()));
  // Again, left to end this time; the banner still waits after that step.
  await addWithMicrosoft('kim@outlook.com');
  if (!(await bannerWaits())) throw new Error("the dialog's Cancel stopped the banner's sign-in");
  // The hold goes: both end, each in its own place.
  await rm(HOLD);
  await waitUntil('the Microsoft account added', async () => (await foldersOf('Kim')).includes('Inbox'));
  await waitUntil('the dialog closed after its sign-in', async () => !(await dialogOpen()));
  await waitUntil('the banner naming Carol alone', async () =>
    (await title()) === 'Carol Yahoo is offline. Sign in again to reconnect.',
  );
  await waitUntil('the bare verb for one account', async () => (await button()) === 'Update password');
  if ((await warned()) !== 'Carol Yahoo') throw new Error(`warning marks on ${await warned()}`);

  // 3. Carol: her page opens at the password; a new one clears the banner.
  await press(`${BANNER} button`);
  await waitUntil("Carol's page", async () =>
    (await value(`document.querySelector('${PREFS} .account-hero-name')?.textContent ?? null`)) === 'Carol Yahoo',
  );
  await waitUntil('the password field focused', passwordHasFocus);
  await waitUntil('the page scrolled to the password', passwordInView);
  const box = await app.find('xpath', passwordField);
  const was = (await passwordValue()) ?? MASK;
  await app.type(box, END + BACKSPACE.repeat(was.length) + 'good-password');
  await waitUntil('the new password typed', async () => (await passwordValue()) === 'good-password');
  await waitUntil('Save to be enabled', saveEnabled);
  await press(`${PREFS} .button-row.suggested`);
  await waitUntil('the banner gone', async () => (await title()) === null);
  await waitUntil('no warning marks', async () => (await warned()) === '');
  await waitUntil('the placeholder again', async () => (await passwordValue()) === MASK);
  await press(`${PREFS} .round-close`);
  await waitUntil('the window closed', async () => !(await value(`Boolean(document.querySelector('${PREFS}'))`)));

  const opened = (await readFile(process.env.E2E_OPENED_LOG, 'utf8')).trim();
  if (opened) throw new Error(`something was opened: ${opened}`);
  console.log(JSON.stringify({ result: 'PASSED', accounts: await accounts() }));
} finally {
  await app.close();
}
