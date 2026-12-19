// The account page in the real app, on mock data (ALCEDO_MOCK=1 ...
// run-e2e.sh account-settings.mjs). No sign-in is started here: the page's
// "Sign in again" is covered by the bridge tests on the demo's fake flow.
//
// Preferences opens from the main menu; its Accounts tab lists the accounts; Carol's page
// opens from it. Her account is renamed, her chip gets another colour and
// a photo (a picture this check writes into the folder the debug build's
// file dialog answers from, ALCEDO_E2E_PICK_DIR, and deletes again), and her
// password is changed: a password the mock server refuses brings the
// sign-in notice, a good one takes it away, and the field shows the saved
// password's placeholder again after each save. A From address is added and
// a signature written in the shared editor frame, with a picture inserted and one pasted (and two pastes refused). Each change is checked
// where the app shows it after the engine answered. "Account Settings…" in
// the folder pane opens the page again; a new message from Carol's Inbox
// then offers the new From address and carries the new signature.
//
// WebKitWebDriver types capitals as small letters, so everything typed here
// is in small letters. Every wait is on what the page shows, never on time.
import { readFile } from 'node:fs/promises';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const pickDir = process.env.ALCEDO_E2E_PICK_DIR;
if (!pickDir) throw new Error('ALCEDO_E2E_PICK_DIR is not set (run-e2e.sh sets it)');

const PREFS = '.prefs-dialog';
const MASK = '********';
const BACKSPACE = '';
const END = '';
// A 2 × 1 PNG, red then blue: the photo is cut from its middle.
const PNG_BASE64 =
  'iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGO4IwIEdwAHIwIJaMWvLQAAAABJRU5ErkJggg==';
const PHOTO = join(pickDir, 'carol.png');
const LOGO = join(pickDir, 'logo.png');

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const accounts = () => value(`[...document.querySelectorAll('.account')].map((a) => a.getAttribute('aria-label'))`);
  const field = (title) =>
    `//*[contains(@class,"prefs-dialog")]//label[.//*[contains(@class,"entry-title")][.="${title}"]]//input`;
  const input = (title) => waitUntil(`the ${title} field`, () => app.find('xpath', field(title)).catch(() => null));
  const fieldValue = (title) =>
    value(`document.evaluate('${field(title)}', document, null, 9, null).singleNodeValue?.value ?? null`);
  /** Replace what a field holds, as typed. */
  const retype = async (title, text) => {
    const box = await input(title);
    const was = await fieldValue(title);
    await app.type(box, END + BACKSPACE.repeat(was.length) + text);
    await waitUntil(`${title} to read ${text}`, async () => (await fieldValue(title)) === text);
  };
  const saveEnabled = () => value(`document.querySelector('${PREFS} .button-row.suggested')?.disabled === false`);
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
  /** Click `selector` once nothing lies over it (the window's toast sits at
   * the bottom of a small window for a few seconds). */
  const press = async (selector) => {
    await waitUntil(`${selector} to be uncovered`, async () => (await coveredBy(selector)) === '');
    await app.click(await element(selector));
  };
  const save = async () => {
    await waitUntil('Save to be enabled', saveEnabled);
    await press(`${PREFS} .button-row.suggested`);
    await waitUntil('the page saved', async () => !(await saveEnabled()));
  };
  const heroName = () => value(`document.querySelector('${PREFS} .account-hero-name')?.textContent ?? null`);
  const banner = () => value(`document.querySelector('.auth-banner .auth-banner-title')?.textContent ?? ''`);
  // A menu item's label (the shortcut is beside it in the same button).
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const paneChip = (label) => `.account[aria-label="${label}"] .account-header .avatar`;

  await waitUntil('the folders', async () => (await accounts()).length === 3, 30_000);

  // Preferences from the main menu, then its Accounts tab: the Accounts list.
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(
    await waitUntil('Preferences in the main menu', () =>
      app.find('xpath', menuItem('Preferences')).catch(() => null),
    ),
  );
  await app.click(
    await waitUntil('the Accounts tab', () =>
      app.find('xpath', `//*[contains(@class,"prefs-tabs")]//button[.//span[.="Accounts"]]`).catch(() => null),
    ),
  );
  await waitUntil('the Accounts list', async () =>
    (await value(`[...document.querySelectorAll('${PREFS} .action-row .row-title')].map((t) => t.textContent).join('|')`)) ===
    'Alice Gmail|Bob Outlook|Carol Yahoo|Add Account',
  );
  await app.click(await app.find('xpath', `//*[contains(@class,"prefs-dialog")]//button[.//*[.="Carol Yahoo"]]`));
  await waitUntil("Carol's page", async () => (await heroName()) === 'Carol Yahoo');
  if ((await fieldValue('Password')) !== MASK) throw new Error('the saved password is not shown as the placeholder');

  // 1. A new name: the folder pane shows it once the engine saved it.
  await retype('Account name', 'carol home');
  await waitUntil('the hero to follow the name', async () => (await heroName()) === 'carol home');
  await save();
  await waitUntil('the new name in the folder pane', async () => (await accounts()).includes('carol home'));
  await waitUntil('the saved toast', async () =>
    (await value(`document.querySelector('${PREFS} .dialog-toast')?.textContent ?? ''`)) === 'Account saved',
  );

  // 2. Another chip colour, from the palette.
  await app.click(await element(`${PREFS} .color-button`));
  await waitUntil('the palette in place', () =>
    value(`document.querySelector('.color-popover')?.style.visibility === ''`),
  );
  await app.click(await element('.color-popover [aria-label="#26a269"]'));
  await save();
  await waitUntil('the new colour in the folder pane', async () =>
    (await value(`getComputedStyle(document.querySelector('${paneChip('carol home')}')).backgroundColor`)) ===
    'rgb(38, 162, 105)',
  );

  // 3. A photo: the "dialog" answers with the picture written here. The page
  // shows it from the app's own scheme before Save, the folder pane after.
  mkdirSync(pickDir, { recursive: true });
  writeFileSync(PHOTO, Buffer.from(PNG_BASE64, 'base64'));
  try {
    await app.click(await element(`${PREFS} .photo-row .row-activate`));
    await waitUntil('the cropped photo on the page', () =>
      value(`(() => {
        const img = document.querySelector('${PREFS} .account-hero img');
        return Boolean(img && img.src.includes('/avatar/') && img.src.includes('/pending') && img.complete && img.naturalWidth === 256);
      })()`),
    );
  } finally {
    rmSync(PHOTO, { force: true });
  }
  await waitUntil('the photo row to say so', async () =>
    (await value(`document.querySelector('${PREFS} .photo-row .row-detail')?.textContent`)) === 'Cropped to a circle',
  );
  await save();
  await waitUntil('the photo in the folder pane', () =>
    value(`(() => {
      const img = document.querySelector('${paneChip('carol home')}');
      return Boolean(img && img.tagName === 'IMG' && !img.src.includes('/pending') && img.complete && img.naturalWidth === 256);
    })()`),
  );

  // 4. A new password. The mock server refuses this one: Carol must sign in
  // again. The field shows the placeholder again after the save.
  await retype('Password', 'wrong-password');
  await save();
  await waitUntil('the sign-in banner', async () =>
    (await banner()) === 'carol home is offline. Sign in again to reconnect.',
  );
  await waitUntil('the placeholder again', async () => (await fieldValue('Password')) === MASK);
  await retype('Password', 'good-password');
  await save();
  await waitUntil('the banner gone', async () => (await banner()) === '');
  await waitUntil('the placeholder again', async () => (await fieldValue('Password')) === MASK);

  // 5. A From address: "Add Address" opens GNOME's dialog; the address the
  // engine saved shows in the group.
  const fromRows = () =>
    value(`[...document.querySelectorAll('${PREFS} .from-address .row-title')].map((t) => t.textContent).join('|')`);
  await press(`${PREFS} .add-address`);
  const identityField = (title) =>
    `//*[contains(@class,"identity-dialog")]//label[.//*[contains(@class,"entry-title")][.="${title}"]]//input`;
  await app.type(
    await waitUntil('the From address dialog', () => app.find('xpath', identityField('Name')).catch(() => null)),
    'carol work',
  );
  await app.type(await app.find('xpath', identityField('Email')), 'carol.work@yahoo.com');
  await app.click(await element('.identity-dialog .pill.suggested'));
  await waitUntil('the dialog gone', async () => !(await value(`Boolean(document.querySelector('.identity-dialog'))`)));
  await waitUntil('the new From address on the page', async () => (await fromRows()) === 'carol.work@yahoo.com');

  // 6. The signature, in the shared editor frame. The plain-text preview
  // follows what is typed; Save puts the first line on the Signature row.
  const signatureRow = () => value(`document.querySelector('${PREFS} .signature-row .row-detail')?.textContent ?? null`);
  if ((await signatureRow()) !== 'None') throw new Error('Carol starts with no signature');
  await press(`${PREFS} .signature-row .row-activate`);
  const editorFrame = '.signature-dialog iframe.editor-frame';
  /** Run `script` inside the signature's editor frame. */
  const inEditor = async (script) => {
    await app.frame(await element(editorFrame));
    try {
      return await value(script);
    } finally {
      await app.topFrame();
    }
  };
  await waitUntil('the signature editor ready', async () => {
    try {
      return await inEditor(`document.getElementById('editor')?.isContentEditable === true`);
    } catch {
      return false;
    }
  });
  await app.run(`document.querySelector('${editorFrame}').scrollIntoView({ block: 'center' })`);
  await app.frame(await element(editorFrame));
  await app.run(`const box = document.getElementById('editor');
    box.focus();
    const range = document.createRange();
    range.selectNodeContents(box);
    range.collapse(true);
    getSelection().removeAllRanges();
    getSelection().addRange(range);`);
  await app.request('POST', '/actions', {
    actions: [
      {
        type: 'key',
        id: 'keyboard',
        actions: [...'carol at home'].flatMap((key) => [
          { type: 'keyDown', value: key },
          { type: 'keyUp', value: key },
        ]),
      },
    ],
  });
  await app.topFrame();
  const preview = () => value(`document.querySelector('.signature-preview')?.textContent ?? ''`);
  await waitUntil('the plain-text preview', async () => (await preview()) === 'Hi,\n-- \ncarol at home');
  // Insert image: the "dialog" answers with a picture written here; it shows
  // in the editor from the app's own scheme, and Save keeps it.
  writeFileSync(LOGO, Buffer.from(PNG_BASE64, 'base64'));
  try {
    await app.click(await element('.signature-dialog button[aria-label="Insert image"]'));
    await waitUntil('the picture in the editor', async () =>
      inEditor(`(() => {
        const img = document.querySelector('#editor img');
        return Boolean(img && img.src.includes('/cid/') && img.complete && img.naturalWidth === 2);
      })()`),
    );
  } finally {
    rmSync(LOGO, { force: true });
  }
  // A picture pasted into the editor takes the composer's road: raw bytes to
  // Rust, which checks them. WebKitWebDriver has no way to put a picture on the
  // clipboard, so the paste event is made in the frame (a DataTransfer holding
  // a File), which runs the frame's own paste handler and everything after it.
  const pasteInEditor = (script) =>
    inEditor(`(() => {
      const box = document.getElementById('editor');
      box.focus();
      const data = new DataTransfer();
      data.items.add(${script});
      box.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
      return true;
    })()`);
  const imagesInEditor = () => inEditor(`document.querySelectorAll('#editor img').length`);
  const dialogToast = () => value(`document.querySelector('.signature-dialog .dialog-toast')?.textContent ?? null`);
  if ((await imagesInEditor()) !== 1) throw new Error('the editor starts with the one picture');
  await pasteInEditor(
    `new File([Uint8Array.from(atob('${PNG_BASE64}'), (c) => c.charCodeAt(0))], 'clip.png', { type: 'image/png' })`,
  );
  await waitUntil('the pasted picture in the editor', async () => (await imagesInEditor()) === 2);
  // What is no picture is refused by Rust, whatever the page calls it.
  await pasteInEditor(`new File(['<svg onload=alert(1)>'], 'clip.png', { type: 'image/png' })`);
  await waitUntil('the refusal of a paste that is no picture', async () => (await dialogToast()) === 'Could not paste that image');
  // One over the limit is refused by the page, and Rust tells the person.
  await pasteInEditor(`new File([new Uint8Array(10 * 1024 * 1024 + 1)], 'big.png', { type: 'image/png' })`);
  await waitUntil('the refusal of a paste that is too big', async () => /too large to paste/.test((await dialogToast()) ?? ''));
  if ((await imagesInEditor()) !== 2) throw new Error('a refused picture went in');
  await app.click(await element('.signature-dialog .pill.suggested'));
  await waitUntil('the dialog gone', async () => !(await value(`Boolean(document.querySelector('.signature-dialog'))`)));
  await waitUntil('the signature row', async () => (await signatureRow()) === 'carol at home');
  // Opened again, the editor shows the saved picture.
  await press(`${PREFS} .signature-row .row-activate`);
  await waitUntil('the saved picture in the editor', async () => {
    try {
      return await inEditor(`(() => {
        const img = document.querySelector('#editor img');
        return Boolean(img && img.src.includes('/cid/') && img.complete && img.naturalWidth === 2);
      })()`);
    } catch {
      return false;
    }
  });
  await app.click(await element('.signature-dialog .pill'));
  await waitUntil('the dialog gone', async () => !(await value(`Boolean(document.querySelector('.signature-dialog'))`)));

  // The window closes; "Account Settings…" opens the page again.
  await app.click(await element(`${PREFS} .round-close`));
  await waitUntil('the window closed', async () => !(await value(`Boolean(document.querySelector('${PREFS}'))`)));
  // The message list draws the photo too; a search shows the chip column.
  await app.type(await element('.search-field input'), 'to:carol\uE007');
  await waitUntil('the photo in the message list', () =>
    value(`(() => {
      const img = document.querySelector('.col-account-chip[aria-label="carol home"] img.avatar-photo');
      return Boolean(img && img.complete && img.naturalWidth === 256);
    })()`),
  );

  const carolHeader = '.account[aria-label="carol home"] .account-header';
  await waitUntil("Carol's heading in view", async () => (await coveredBy(carolHeader)) === '');
  await app.rightClick(await element(carolHeader));
  await app.click(
    await waitUntil('Account Settings in the menu', () =>
      app.find('xpath', menuItem('Account Settings…')).catch(() => null),
    ),
  );
  await waitUntil("Carol's page again", async () => (await heroName()) === 'carol home');

  await app.click(await element(`${PREFS} .round-close`));
  await waitUntil('the window closed', async () => !(await value(`Boolean(document.querySelector('${PREFS}'))`)));

  // 7. A new message from Carol's Inbox: the From list offers the address
  // added on the page, and the body carries the signature written there.
  // WebKitWebDriver's right-click above ends with a left-button mouseup and
  // click (seen in its event trace), which folds Carol's folders away; open
  // them again.
  if ((await value(`document.querySelector('${carolHeader}').getAttribute('aria-expanded')`)) === 'false') {
    await app.click(await element(carolHeader));
  }
  const carolInbox = '.account[aria-label="carol home"] .folder-button.kind-inbox';
  await waitUntil("Carol's Inbox in view", async () => (await value(`Boolean(document.querySelector('${carolInbox}'))`)) && (await coveredBy(carolInbox)) === '');
  await app.click(await element(carolInbox));
  await waitUntil("Carol's Inbox", () => value(`document.querySelector('${carolInbox}')?.getAttribute('aria-current') === 'true'`));
  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => value(`document.querySelector('${compose}')?.disabled === false`));
  await app.click(await element(compose));
  const body = () => value(`document.querySelector('textarea[aria-label="Message body"]')?.value ?? ''`);
  await waitUntil('the new signature in the message', async () => (await body()).includes('-- \ncarol at home'));
  await app.click(await element('button[aria-label="Choose a From address"]'));
  const fromChoices = () => value(`[...document.querySelectorAll('.composer-choices [role="option"]')].map((o) => o.textContent).join('|')`);
  await waitUntil('the new From address offered', async () =>
    (await fromChoices()) === 'carol@yahoo.com|carol work <carol.work@yahoo.com>',
  );

  const opened = (await readFile(process.env.E2E_OPENED_LOG, 'utf8')).trim();
  if (opened) throw new Error(`something was opened: ${opened}`);
  console.log(JSON.stringify({ result: 'PASSED', accounts: await accounts() }));
} finally {
  rmSync(PHOTO, { force: true });
  rmSync(LOGO, { force: true });
  await app.close();
}
