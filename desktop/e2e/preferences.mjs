// The Preferences tabs in the real app, on mock data (ALCEDO_MOCK=1 ...
// run-e2e.sh preferences.mjs). Nothing signs in and nothing is sent: the one
// message sent here is taken back with Undo during its delay.
//
// 1. Preferences from the main menu opens on General; every tab shows its
//    first group.
// 2. "Show message previews" off and on: the list's preview lines follow.
// 3. Grouping "Conversations": the list shows thread buttons, and the file
//    keeps the mode.
// 4. Undo send "10 seconds": a new message's Send says "Sending in 10
//    seconds" (then Undo).
// 5. A risky-extension list typed with spaces and a dot: on Enter it is kept
//    tidy ("Risky extensions saved"), and still so after closing and opening
//    the window again (which opens on the tab it last showed) and in the file.
// 6. The tracking pixel URL is greyed until "Insert tracking pixel" is on.
// 7. The message left open in step 4 shows GNOME's notice while the pixel or
//    read receipts are on, and loses it when both go off (a live setting
//    change with an open message).
// 8. Snippets: a refused name says why under the fields; a snippet is added,
//    renamed, put into that message from its snippet menu, "Manage snippets…"
//    opens Preferences on Composing, and the trash button deletes it.
//
// WebKitWebDriver types capitals as small letters, so everything typed here
// is in small letters. Every wait is on what the page or the file shows.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
const settingsFile = join(configDir, 'settings-mock.json');

const PREFS = '.prefs-dialog';
const END = '';
const BACKSPACE = '';
const ENTER = '';

/** The settings file as the app last wrote it ({} before its first save). */
function stored() {
  try {
    return JSON.parse(readFileSync(settingsFile, 'utf8'));
  } catch {
    return {};
  }
}

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const groupTitles = () => value(`[...document.querySelectorAll('${PREFS} .prefs-group-title')].map((t) => t.textContent).join('|')`);
  const isOpen = () => value(`Boolean(document.querySelector('${PREFS}'))`);
  const toast = () => value(`document.querySelector('${PREFS} .dialog-toast')?.textContent ?? ''`);
  const tabPath = (label) => `//*[contains(@class,"prefs-tabs")]//button[.//span[.="${label}"]]`;
  /** The tab `label`, once nothing lies over it (the main window's toasts
   * sit over the window's foot for a few seconds). */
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
  const switchOf = (title) => `${PREFS} button[role="switch"][aria-label="${title}"]`;
  const isOn = (title) => value(`document.querySelector('${switchOf(title)}')?.getAttribute('aria-checked') === 'true'`);
  const fieldPath = (title) =>
    `//*[contains(@class,"prefs-dialog")]//label[.//*[contains(@class,"entry-title")][.="${title}"]]//input`;
  const fieldState = (title) =>
    value(`(() => {
      const input = document.evaluate('${fieldPath(title)}', document, null, 9, null).singleNodeValue;
      return input ? { text: input.value, disabled: input.disabled } : null;
    })()`);
  const previews = () => value(`document.querySelectorAll('.row:not(.placeholder) .preview').length`);
  const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`);

  const openPreferences = async () => {
    await app.click(await element('button[aria-label="Main Menu"]'));
    await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
    await waitUntil('the Preferences window', isOpen);
  };
  const closePreferences = async () => {
    await app.click(await element(`${PREFS} .round-close`));
    await waitUntil('the window to close', async () => !(await isOpen()));
  };
  const choose = async (rowTitle, option) => {
    await app.click(await byXpath(`the ${rowTitle} row`, `//*[contains(@class,"prefs-dialog")]//button[contains(@class,"choice-button")][.//*[contains(@class,"row-title")][.="${rowTitle}"]]`));
    await app.click(await byXpath(`${option} in the list`, `//ul[contains(@class,"choice-popover")]//button[.//span[.="${option}"]]`));
    await waitUntil(`${rowTitle} to show ${option}`, async () =>
      (await value(`[...document.querySelectorAll('${PREFS} .choice-button')]
        .find((b) => b.querySelector('.row-title')?.textContent === '${rowTitle}')
        ?.querySelector('.choice-value')?.textContent ?? ''`)) === option,
    );
  };

  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);

  // 1. Every tab.
  await openPreferences();
  await waitUntil('General first', async () => (await shownTab()) === 'General');
  const firstGroups = {
    General: 'Desktop',
    Appearance: 'Theme',
    Composing: 'Messages',
    Privacy: 'Incoming mail',
    Contacts: 'Address book',
  };
  for (const [label, first] of Object.entries(firstGroups)) {
    await app.click(await tab(label));
    await waitUntil(`${label}'s groups`, async () => (await groupTitles()).split('|')[0] === first);
  }
  await app.click(await tab('Accounts'));
  await waitUntil('the Accounts list', async () =>
    (await value(`[...document.querySelectorAll('${PREFS} .action-row .row-title')].map((t) => t.textContent).join('|')`)) ===
    'Alice Gmail|Bob Outlook|Carol Yahoo|Add Account',
  );

  // 2. Message previews: the list follows the switch.
  await app.click(await tab('General'));
  const previewTitle = 'Show message previews';
  await waitUntil('the previews switch', () => value(`Boolean(document.querySelector('${switchOf(previewTitle)}'))`));
  const previewsOn = await isOn(previewTitle);
  await waitUntil('the list to match the switch', async () => ((await previews()) > 0) === previewsOn);
  await app.click(await element(switchOf(previewTitle)));
  await waitUntil('the list to follow', async () => ((await previews()) > 0) === !previewsOn);
  await waitUntil('the switch to follow', async () => (await isOn(previewTitle)) === !previewsOn);
  await waitUntil('the file to keep it', () => stored().show_message_preview === !previewsOn);
  await app.click(await element(switchOf(previewTitle)));
  await waitUntil('the list to follow back', async () => ((await previews()) > 0) === previewsOn);

  // 3. Grouping.
  await choose('Grouping', 'Conversations');
  await waitUntil('the file to keep conversations', () => stored().message_list_mode === 'conversation');
  await waitUntil('thread buttons in the list', () => value(`Boolean(document.querySelector('.thread-slot button'))`));

  // 4. Undo send: 10 seconds, then a send says so.
  await app.click(await tab('Composing'));
  await choose('Undo send', '10 seconds');
  await waitUntil('the file to keep 10 s', () => stored().send_delay_seconds === 10);
  await closePreferences();
  await app.click(await element('.rail-button[aria-label="Compose"]'));
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await app.type(await element('.composer input[aria-label="To"]'), 'pat@example.com');
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), 'delay');
  await app.click(await element('.composer-send'));
  await waitUntil('the 10 second countdown', async () => (await toasts()).includes('Sending in 10 seconds'));
  await app.click(
    await app.find('xpath', `//*[contains(@class,'toast')][span[normalize-space()='Sending in 10 seconds']]//button[normalize-space()='Undo']`),
  );
  await waitUntil('the message back', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await waitUntil('the countdown to go', async () => !(await toasts()).includes('Sending in 10 seconds'));

  // 5. A list typed with spaces: kept tidy, and still so after reopening.
  await openPreferences();
  await waitUntil('Composing again (the last tab)', async () => (await shownTab()) === 'Composing');
  await app.click(await tab('Privacy'));
  const risky = 'Risky extensions';
  const before = await waitUntil('the risky list', () => fieldState(risky));
  await app.type(await app.find('xpath', fieldPath(risky)), END + BACKSPACE.repeat(before.text.length) + 'exe,  bat   .js' + ENTER);
  await waitUntil('the tidy list', async () => (await fieldState(risky))?.text === 'exe, bat, js');
  await waitUntil('the saved toast', async () => (await toast()) === 'Risky extensions saved');
  await waitUntil('the file to keep the list', () => JSON.stringify(stored().risky_attachment_extensions) === '["exe","bat","js"]');
  await closePreferences();
  await openPreferences();
  await waitUntil('Privacy again', async () => (await shownTab()) === 'Privacy');
  await waitUntil('the list still tidy', async () => (await fieldState(risky))?.text === 'exe, bat, js');

  // 6. The tracking URL waits for its switch.
  await app.click(await byXpath('Open tracking', `//*[contains(@class,"prefs-dialog")]//button[contains(@class,"expander-row")]`));
  const url = 'Tracking pixel URL';
  await waitUntil('the URL row', () => fieldState(url));
  if (!(await fieldState(url)).disabled) throw new Error('the tracking URL is editable while the pixel is off');
  await app.click(await element(switchOf('Insert tracking pixel')));
  await waitUntil('the URL to be editable', async () => (await fieldState(url))?.disabled === false);
  await waitUntil('the file to keep the switch', () => stored().insert_tracking_pixel === true);

  // 7. The notice in the open message, behind the window.
  const notice = () => value(`document.querySelector('.composer-disclosure')?.textContent ?? ''`);
  const PIXEL = 'A tracking image will be inserted.';
  const RECEIPT = 'Recipients may be notified when this is read.';
  await waitUntil('the pixel notice in the open message', async () => (await notice()) === PIXEL);
  await app.click(await element(switchOf('Request read receipts')));
  await waitUntil('both notices', async () => (await notice()) === `${RECEIPT} ${PIXEL}`);
  await waitUntil('the file to keep read receipts', () => stored().request_mdn === true);
  await app.click(await element(switchOf('Request read receipts')));
  await app.click(await element(switchOf('Insert tracking pixel')));
  await waitUntil('no notice', async () => (await notice()) === '');
  await waitUntil('the file to keep both off', () => stored().request_mdn === false && stored().insert_tracking_pixel === false);

  // 8. Snippets.
  await app.click(await tab('Composing'));
  const rowNames = () => value(`[...document.querySelectorAll('${PREFS} .snippet-row .row-title')].map((t) => t.textContent).join('|')`);
  const EDITOR = '.snippet-dialog';
  const editorOpen = () => value(`Boolean(document.querySelector('${EDITOR}'))`);
  const editorInButton = (label) => `//*[contains(@class,"snippet-dialog")]//button[normalize-space()="${label}"]`;
  await waitUntil('the demo snippets', async () => (await rowNames()) === 'Thanks|Meeting request|Out of office');

  // A name the demo has already, in other letters: refused under the fields.
  await app.click(await byXpath('Add Snippet', `//*[contains(@class,"prefs-dialog")]//button[contains(@class,"snippet-add")]`));
  await waitUntil('the editor', editorOpen);
  await app.type(await element(`${EDITOR} .entry-row input`), 'thanks');
  await app.click(await byXpath('Save', editorInButton('Save')));
  await waitUntil('the refusal', async () =>
    (await value(`document.querySelector('${EDITOR} .snippet-error')?.textContent ?? ''`)) === 'A snippet with this name already exists',
  );
  if ((await rowNames()) !== 'Thanks|Meeting request|Out of office') throw new Error('a refused snippet was added');
  // The same editor then takes another name.
  await app.type(await element(`${EDITOR} .entry-row input`), BACKSPACE.repeat(6) + 'hello');
  await app.type(await element(`${EDITOR} textarea`), 'kind regards');
  await app.click(await byXpath('Save', editorInButton('Save')));
  await waitUntil('the editor to close', async () => !(await editorOpen()));
  await waitUntil('the new snippet last', async () => (await rowNames()) === 'Thanks|Meeting request|Out of office|hello');

  // Rename it: its row opens the editor with its words.
  await app.click(await byXpath('the hello row', `//*[contains(@class,"snippet-row")]//button[.//*[contains(@class,"row-title")][.="hello"]]`));
  await waitUntil('the editor on hello', async () =>
    (await value(`document.querySelector('${EDITOR} .entry-row input')?.value ?? ''`)) === 'hello',
  );
  if ((await value(`document.querySelector('${EDITOR} textarea').value`)) !== 'kind regards') throw new Error('the editor lost the text');
  await app.type(await element(`${EDITOR} .entry-row input`), END + BACKSPACE.repeat(5) + 'greeting');
  await app.click(await byXpath('Save', editorInButton('Save')));
  await waitUntil('the new name in place', async () => (await rowNames()) === 'Thanks|Meeting request|Out of office|greeting');

  // Use it from the open message's snippet menu. The window is left on
  // Privacy, so "Manage snippets…" must bring it back to Composing.
  await app.click(await tab('Privacy'));
  await closePreferences();
  const bodyNow = () => value(`document.querySelector('.composer textarea').value`);
  const snippetMenu = async () => app.click(await element('.composer [aria-label="Insert snippet"]'));
  await snippetMenu();
  await app.click(await byXpath('greeting in the menu', `//*[@role='menuitem'][normalize-space()='greeting']`));
  await waitUntil('the snippet in the message', async () => (await bodyNow()).includes('kind regards'));

  await snippetMenu();
  await app.click(await byXpath('Manage snippets…', `//*[@role='menuitem'][normalize-space()='Manage snippets…']`));
  await waitUntil('the Preferences window', isOpen);
  await waitUntil('Composing, not the last tab', async () => (await shownTab()) === 'Composing');

  // Delete from the row's trash button.
  await app.click(await byXpath('the greeting trash button', `//*[contains(@class,"prefs-dialog")]//button[@aria-label="Delete: greeting"]`));
  await waitUntil('the snippet gone', async () => (await rowNames()) === 'Thanks|Meeting request|Out of office');
  await closePreferences();
  await snippetMenu();
  await waitUntil('the menu without it', () =>
    value(`[...document.querySelectorAll('[role="menuitem"]')].map((i) => i.textContent).join('|') === 'Thanks|Meeting request|Out of office|Manage snippets…'`),
  );

  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
