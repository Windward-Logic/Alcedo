// Moving mail in the real app, on mock data: archive by keyboard and undo it,
// move through the folder picker, copy from the row menu and drop a row on a
// folder. WebDriver cannot carry a drag as far as the drop, so the drag events
// are made in the page: this covers the app's handling of them, not the
// pointer. Run with ALCEDO_MOCK=1 ... run-e2e.sh move.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ENTER = '';
const ARROW_DOWN = '';
// Only the third demo account has an Archive folder.
const ACCOUNT = '.account[aria-label="Carol Yahoo"]';

const app = await openApp(application);
try {
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const toasts = () => app.run(`return [...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`);
  const toastShown = (wanted) => waitUntil(`the toast ${wanted}`, async () => (await toasts()).includes(wanted));
  const row = (number) => `.row[aria-rowindex="${number}"]:not(.placeholder)`;
  const rowShown = (number) =>
    waitUntil(`row ${number}`, () => app.run(`return Boolean(document.querySelector('${row(number)}'))`), 30_000);
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const keyInList = async (keys) => app.type(await element('.list-scroll'), keys);
  const subjectOfRow = (number) => text(`${row(number)} .subject-line`);
  const total = async () => Number((await text('.status-selection')).split(' of ')[1]);
  const showFolder = async (kind) => {
    const button = `${ACCOUNT} .folder-button.kind-${kind}`;
    // At start-up the window can still be settling, which undoes the scroll and
    // sends the click elsewhere; choosing a folder twice does no harm.
    await waitUntil(`the ${kind} folder`, async () => {
      await app.run(`document.querySelector('${button}').scrollIntoView({ block: 'center' })`);
      await clickOn(button);
      await pause(200);
      return app.run(`return document.querySelector('${button}').getAttribute('aria-current') === 'true'`);
    });
  };
  const listed = (subject) =>
    app.run(
      `return [...document.querySelectorAll('.subject-line')].some((s) => s.textContent === ${JSON.stringify(subject)})`,
    );

  await rowShown(1);
  await showFolder('inbox');
  await rowShown(2);
  await waitUntil('the first mail to open', async () => (await text('.reader-subject')) === (await subjectOfRow(1)));
  const subject = await subjectOfRow(1);
  const next = await subjectOfRow(2);
  const before = await total();

  // Archive by keyboard: it goes at once and the next one opens.
  await keyInList('e');
  await textIs('.status-selection', `1 of ${before - 1}`);
  await textIs('.reader-subject', next);
  await toastShown('Message archived');

  // Undo: it returns, selected and open.
  await clickOn('.toast-button');
  await textIs('.status-selection', `1 of ${before}`);
  await textIs(`.row[aria-selected="true"] .subject-line`, subject);
  await toastShown('Message moved back');

  // Archive again: the engine really holds it in Archive.
  await keyInList('e');
  await textIs('.status-selection', `1 of ${before - 1}`);
  await showFolder('archive');
  await textIs(`${row(1)} .subject-line`, subject);
  await showFolder('inbox');
  await textIs(`${row(1)} .subject-line`, next);

  // The picker, from the keyboard: filter, choose, move.
  await keyInList('v');
  await textIs('.picker h2', 'Move to Folder');
  const filter = await element('.picker-filter');
  await app.type(filter, 'trash');
  await waitUntil('one folder left', () => app.run(`return document.querySelectorAll('.picker-row').length === 1`));
  await app.type(filter, `${ARROW_DOWN}${ENTER}`);
  await toastShown('Message moved to Trash');
  await waitUntil('the row to go', async () => !(await listed(next)));

  // The row menu: copy, which keeps the row.
  const copied = await subjectOfRow(1);
  await app.rightClick(await element(row(1)));
  await app.click(await app.find('xpath', `//button[@role="menuitem"][.="Copy to Folder…"]`));
  await textIs('.picker h2', 'Copy to Folder');
  await app.type(await element('.picker-filter'), `archive${ARROW_DOWN}${ENTER}`);
  await toastShown('Message copied to Archive');
  await textIs(`${row(1)} .subject-line`, copied);

  // Drag a row onto a folder.
  const junk = `${ACCOUNT} .folder-button.kind-junk`;
  const left = await total();
  const taken = await app.run(`
    const data = new DataTransfer();
    const fire = (target, type) => {
      const event = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data });
      return !target.dispatchEvent(event);
    };
    const from = document.querySelector('${row(1)}');
    const to = document.querySelector('${junk}').closest('li');
    fire(from, 'dragstart');
    const taken = fire(to, 'dragover');
    fire(to, 'drop');
    return taken;`);
  if (!taken) throw new Error('the folder did not take the drag');
  await toastShown('Message moved to Junk');
  await textIs('.status-selection', `1 of ${left - 1}`);
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
