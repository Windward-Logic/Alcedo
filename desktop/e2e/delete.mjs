// Delete and Undo from the keyboard in the real app, on mock data: delete the
// open mail, undo, check it returns and stays selected; delete three at once;
// then delete for good from Trash, which asks first; last, a delete that mixes
// a mail already in Trash with one that is not asks about both before anything
// moves. Run with
// ALCEDO_MOCK=1 ... run-e2e.sh delete.mjs.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const SHIFT = '\uE008';
const RELEASE = '\uE000';
const ESCAPE = '\uE00C';
const DELETE = '\uE017';
const ARROW_DOWN = '\uE015';
const ENTER = '\uE007';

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
  /** Rows in the list, which the status bar does not give while rows are selected. */
  const rowCount = async () => Number(await app.run(`return document.querySelector('.message-list')?.getAttribute('aria-rowcount') ?? 'NaN'`));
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

  // A mixed delete: a "kickoff" mail is in Trash, another one is not. Searched
  // for in all mail, and deleting both asks about both: No moves nothing; Yes erases the Trash one,
  // moves the other, and its Undo brings back only that one.
  await clickOn('.everything');
  await rowShown(1);
  const searchField = () => app.find('css selector', '.search-field input');
  await app.type(await searchField(), `subject:kickoff${ENTER}`);
  await waitUntil('a kickoff mail', async () => (await text(`${row(1)} .subject-line`)).includes('kickoff'));
  await clickRow(1);
  await keyInList(DELETE);
  await textIs('.toast-text', 'Moved to Trash.');
  // Searches leave Trash out unless the query names a folder.
  await app.type(await searchField(), ` in:anywhere${ENTER}`);
  // Mail in Trash lists among the others by date: find its row, and use the
  // one under it, which is not in Trash.
  const folderOfRow = (number) => text(`${row(number)} .col-folder`);
  const trashRow = await waitUntil('a mail from Trash', async () => {
    for (let number = 1; number <= 3; number += 1) {
      if (await app.run(`return Boolean(document.querySelector('${row(number)}'))`) && (await folderOfRow(number)) === 'Trash') return number;
    }
    return null;
  });
  if ((await folderOfRow(trashRow + 1)) === 'Trash' || (await folderOfRow(trashRow + 1)) === '') {
    throw new Error('no other mail under the one in Trash');
  }
  const kickoffs = await rowCount();
  const kept = await subjectOfRow(trashRow + 1);
  await clickRow(trashRow);
  await keyInList(`${SHIFT}${ARROW_DOWN}${RELEASE}`);
  await textIs('.reader-placeholder', '2 messages selected');
  await keyInList(DELETE);
  await textIs('.dialog h2', 'Delete 2 messages?');
  if ((await rowCount()) !== kickoffs) throw new Error('a row went before the answer');
  await app.type(await app.find('css selector', '.dialog button'), ESCAPE);
  await waitUntil('the dialog to close', async () => (await text('.dialog')) === '');
  if ((await rowCount()) !== kickoffs) throw new Error('No still moved something');
  // The toast of the first delete may still be up; none says a delete began.
  if (/Delet/.test(await text('.toast-text'))) throw new Error('No still started a delete');
  await keyInList(DELETE);
  await textIs('.dialog h2', 'Delete 2 messages?');
  await clickOn('.dialog-buttons .destructive');
  await textIs('.toast-text', 'Deleted 2 messages.');
  await waitUntil('both rows to go', async () => (await rowCount()) === kickoffs - 2);
  await clickOn('.toast-button');
  await waitUntil('only the moved mail back', async () => (await rowCount()) === kickoffs - 1);
  await waitUntil('the moved mail listed', async () =>
    app.run(`return [...document.querySelectorAll('.row:not(.placeholder) .subject-line')].some((line) => line.textContent === ${JSON.stringify(kept)})`));
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
