// Delete and Undo from the keyboard in the real app, on mock data: delete the
// open mail, undo, check it returns and stays selected; delete three at once;
// then delete for good from Trash, which asks first. Run with
// ALCEDO_MOCK=1 ... run-e2e.sh delete.mjs.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const SHIFT = '\uE008';
const RELEASE = '\uE000';
const ESCAPE = '\uE00C';
const DELETE = '\uE017';
const ARROW_DOWN = '\uE015';

const app = await openApp(application);
try {
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const row = (number) => `.row[aria-rowindex="${number}"]:not(.placeholder)`;
  const rowShown = (number) =>
    waitUntil(`row ${number}`, () => app.run(`return Boolean(document.querySelector('${row(number)}'))`), 30_000);
  const clickOn = async (selector) => app.click(await app.find('css selector', selector));
  /** The window is small here: a row may be partly under the list header. */
  const clickRow = async (number) => {
    await rowShown(number);
    await app.run(`document.querySelector('${row(number)}').scrollIntoView({ block: 'center' })`);
    await clickOn(row(number));
  };
  const keyInList = async (keys) => app.type(await app.find('css selector', '.list-scroll'), keys);
  /** The number of rows, from the "2 of 30" in the status bar. */
  const total = async () => Number((await text('.status-selection')).split(' of ')[1]);
  const subjectOfRow = (number) => text(`${row(number)} .subject-line`);

  await clickRow(2);
  const subject = await subjectOfRow(2);
  await textIs('.reader-subject', subject);
  const next = await subjectOfRow(3);
  const before = await total();

  // Delete the open mail: it goes at once and the next one opens.
  await keyInList(DELETE);
  await textIs('.status-selection', `2 of ${before - 1}`);
  await textIs('.reader-subject', next);
  await textIs('.toast-text', 'Moved to Trash.');

  // Undo: it returns where it was, selected and open.
  await clickOn('.toast-button');
  await textIs('.status-selection', `2 of ${before}`);
  await textIs(`.row[aria-selected="true"] .subject-line`, subject);
  await textIs('.reader-subject', subject);

  // Three at once, and back again.
  await keyInList(`${SHIFT}${ARROW_DOWN}${ARROW_DOWN}${RELEASE}`);
  await textIs('.reader-placeholder', '3 messages selected');
  await keyInList(DELETE);
  await textIs('.toast-text', 'Moved 3 messages to Trash.');
  await clickOn('.toast-button');
  await textIs('.reader-placeholder', '3 messages selected');
  await textIs('.status-selection', '3 selected');

  // For good: only from Trash here, and only after a yes.
  await clickRow(2);
  await textIs('.reader-subject', subject);
  await keyInList(DELETE);
  await textIs('.toast-text', 'Moved to Trash.');
  await clickOn('.account[aria-label="Alice Gmail"] .folder-button.kind-trash');
  await textIs(`${row(1)} .subject-line`, subject);
  await clickRow(1);
  await textIs('.reader-subject', subject);
  const inTrash = await total();
  await keyInList(`${SHIFT}${DELETE}${RELEASE}`);
  await textIs('.dialog h2', 'Delete this message permanently?');
  await app.type(await app.find('css selector', '.dialog button'), ESCAPE);
  await waitUntil('the dialog to close', async () => (await text('.dialog')) === '');
  await textIs(`${row(1)} .subject-line`, subject);
  await keyInList(DELETE);
  await textIs('.dialog h2', 'Delete this message permanently?');
  await clickOn('.dialog-buttons .destructive');
  await waitUntil('the row to go', async () => (await subjectOfRow(1)) !== subject);
  if (inTrash > 1) await waitUntil('one row fewer', async () => (await total()) === inTrash - 1);
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
