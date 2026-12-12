// Writing a new mail in the real app, on mock data: the composer takes the
// reader's place, what is typed survives a mail opened over it, a folder
// switch and a page reload, and Discard asks while there is something to lose.
// The demo's first account has a signature: a new message holds it, a snippet
// goes in at the caret, and a change of account swaps the signature without
// touching the text above it.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh compose.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const CONTROL = '';
const RELEASE = '';
const ESCAPE = '';
const ENTER = '\ue007';
const SIGNATURE = '-- \nAlice\nSent from Alcedo';

const app = await openApp(application);
try {
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const shown = () => app.run(`return Boolean(document.querySelector('.composer:not([hidden])'))`);
  const composerShown = () => waitUntil('the composer', shown);
  const composerHidden = () => waitUntil('the composer to hide', async () => !(await shown()));
  const composerGone = () =>
    waitUntil('the composer to close', () => app.run(`return document.querySelector('.composer') === null`));
  const dialogGone = () => waitUntil('the dialog to close', async () => (await text('.dialog')) === '');
  const field = (label) =>
    label === 'To'
      ? app.find('css selector', '.composer input[aria-label="To"]')
      : app.find('xpath', `//section[contains(@class,'composer')]//label[span='${label}']/input`);
  const body = 'textarea[aria-label="Message body"]';
  /** To (its chips, then what is typed after them), Subject and the body as they read now. */
  const written = () =>
    app.run(`const composer = document.querySelector('.composer');
      const subject = [...composer.querySelectorAll('label')]
        .find((row) => row.querySelector('span').textContent === 'Subject').querySelector('input').value;
      const to = composer.querySelector('input[aria-label="To"]');
      const chips = [...composer.querySelectorAll('.recipient-chip-name')].map((chip) => chip.textContent);
      return [[...chips, to.value].filter(Boolean).join(', '), subject, composer.querySelector('textarea').value].join('|')`);
  const wanted = `pat@example.com|Lunch|See you at noon.\n${SIGNATURE}`;
  const stillWritten = () => waitUntil('the draft as typed', async () => (await written()) === wanted);

  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => app.run(`return document.querySelector('${compose}')?.disabled === false`), 30_000);
  await clickOn(compose);
  await composerShown();
  await waitUntil('the keyboard in To', () =>
    app.run(`return document.activeElement?.getAttribute('aria-label') === 'To'`));
  await app.type(await field('To'), 'pat@example.com');
  await app.type(await field('Subject'), 'Lunch');
  // The new message holds the account's signature; the text goes above it.
  // Typing starts at the end of the box; these keys take the caret to the start.
  const START = '\ue013'.repeat(12) + '\ue011';
  const bodyNow = () => app.run(`return document.querySelector('.composer textarea').value`);
  await waitUntil('the signature in a new message', async () => (await bodyNow()) === SIGNATURE);
  // Whoever reaches the box by keyboard (Tab) finds the caret at the start,
  // above the signature, where they expect to write.
  const caret = await app.run(`const box = document.querySelector('.composer textarea'); box.focus(); return [box.selectionStart, box.selectionEnd]`);
  if (caret.join() !== '0,0') throw new Error(`the caret is not at the start of a new message: ${caret}`);
  await app.type(await element(body), `${START}See you at noon.${ENTER}`);
  await stillWritten();

  // Discard asks, and Keep editing keeps everything.
  await clickOn('.composer [aria-label="Discard Draft"]');
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons button');
  await dialogGone();
  await stillWritten();

  // A mail picked from the list covers the composer; Compose brings it back.
  const row = '.row[aria-rowindex="2"]:not(.placeholder)';
  await waitUntil('row 2', () => app.run(`return Boolean(document.querySelector('${row}'))`), 30_000);
  await app.run(`document.querySelector('${row}').scrollIntoView({ block: 'center' })`);
  await clickOn(row);
  await composerHidden();
  await textIs('.reader-subject', await text(`${row} .subject-line`));
  await clickOn(compose);
  await composerShown();
  await stillWritten();

  // Another folder, and back: the composer stays.
  await clickOn('.account[aria-label="Alice Gmail"] .folder-button.kind-trash');
  await clickOn('.everything');
  await composerShown();
  await stillWritten();

  // A reload: Rust has all of it.
  await pause(500);
  await app.run('location.reload()');
  await pause(500);
  await composerShown();
  await stillWritten();

  // Delete closes it.
  await clickOn('.composer [aria-label="Discard Draft"]');
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons .destructive');
  await composerGone();

  // Ctrl+N starts an empty one, which Escape closes without a question.
  await app.type(await element('.list-scroll'), `${CONTROL}n${RELEASE}`);
  await composerShown();
  await waitUntil('empty fields, a signature only', async () => (await written()) === `||${SIGNATURE}`);
  await app.type(await field('To'), ESCAPE);
  await composerGone();
  if ((await text('.dialog')) !== '') throw new Error('an empty draft asked before closing');

  // Snippets, the signature and the account (the demo's first account has a
  // signature, the second has none).
  await app.type(await element('.list-scroll'), `${CONTROL}n${RELEASE}`);
  await composerShown();
  await waitUntil('a new message', async () => (await bodyNow()) === SIGNATURE);
  await app.type(await element(body), `${START}Hi${ENTER}${ENTER}`);
  // The caret goes between the two new lines, where a snippet is put in.
  await app.run(`const box = document.querySelector('.composer textarea'); box.focus(); box.setSelectionRange(3, 3)`);
  const tool = (name) => app.find('css selector', `.composer [aria-label="${name}"]`);

  // A snippet goes in where the caret is, above the signature.
  await app.click(await tool('Insert snippet'));
  await app.click(await app.find('xpath', `//*[@role='menuitem'][normalize-space()='Thanks']`));
  const withSnippet = 'Hi\nThank you, I appreciate it.';
  await waitUntil('the snippet above the signature', async () => (await bodyNow()).startsWith(withSnippet));
  if (!(await bodyNow()).endsWith(SIGNATURE)) throw new Error(`the signature moved: ${await bodyNow()}`);
  // Another account swaps the signature at once, even with typing just before.
  await app.type(await element(body), `${START}Dear Sam,${ENTER}`);
  const accounts = await app.run(`return [...document.querySelectorAll('.composer .composer-account select option')].map((o) => o.value)`);
  if (accounts.length < 2) throw new Error('the demo has two accounts');
  const chooseAccount = (value) =>
    app.run(`const select = document.querySelector('.composer .composer-account select');
      const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set;
      set.call(select, '${value}');
      select.dispatchEvent(new Event('change', { bubbles: true }));`);
  await chooseAccount(accounts[1]);
  await waitUntil('the first account\'s signature to go', async () => !(await bodyNow()).includes('Sent from Alcedo'));
  if (!(await bodyNow()).startsWith(`Dear Sam,\n${withSnippet}`)) throw new Error(`text changed: ${await bodyNow()}`);
  await chooseAccount(accounts[0]);
  await waitUntil('the signature to come back', async () => (await bodyNow()).endsWith(SIGNATURE));
  if (!(await bodyNow()).startsWith(`Dear Sam,\n${withSnippet}`)) throw new Error(`text changed: ${await bodyNow()}`);
  if ((await bodyNow()).split('Sent from Alcedo').length !== 2) throw new Error(`two signatures: ${await bodyNow()}`);

  // The switch takes the signature out and puts it back.
  await app.click(await tool('Include signature'));
  await waitUntil('the signature to go', async () => !(await bodyNow()).includes('Sent from Alcedo'));
  await app.click(await tool('Include signature'));
  await waitUntil('the signature to come back', async () => (await bodyNow()).endsWith(SIGNATURE));

  // Text above the signature asks before Discard closes it.
  await app.type(await element(body), ESCAPE);
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons .destructive');
  await composerGone();

  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
