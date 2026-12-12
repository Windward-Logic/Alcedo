// Writing a new mail in the real app, on mock data: the composer takes the
// reader's place, what is typed survives a mail opened over it, a folder
// switch and a page reload, and Discard asks while there is something to lose.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh compose.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const CONTROL = '';
const RELEASE = '';
const ESCAPE = '';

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
  const wanted = 'pat@example.com|Lunch|See you at noon.';
  const stillWritten = () => waitUntil('the draft as typed', async () => (await written()) === wanted);

  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => app.run(`return document.querySelector('${compose}')?.disabled === false`), 30_000);
  await clickOn(compose);
  await composerShown();
  await waitUntil('the keyboard in To', () =>
    app.run(`return document.activeElement?.getAttribute('aria-label') === 'To'`));
  await app.type(await field('To'), 'pat@example.com');
  await app.type(await field('Subject'), 'Lunch');
  await app.type(await element(body), 'See you at noon.');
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
  await waitUntil('empty fields', async () => (await written()) === '||');
  await app.type(await field('To'), ESCAPE);
  await composerGone();
  if ((await text('.dialog')) !== '') throw new Error('an empty draft asked before closing');

  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
