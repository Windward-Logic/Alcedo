// Selection across the virtual list, on ALCEDO_MOCK=large (50,000 rows):
// click row 1, scroll, Shift+click row 5,000, then drive the selection from the
// keyboard (star, select all, mark read, arrow) and time each step. Run with
// ALCEDO_MOCK=large ... run-e2e.sh select.mjs.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const CTRL = '\uE009';
const SHIFT = '\uE008';
const RELEASE = '\uE000';
const ARROW_DOWN = '\uE015';

const app = await openApp(application);
try {
  const status = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const timings = {};
  /** Do `act`, then wait for `selector` to read `wanted`; keeps how long it took. */
  async function expectStatus(name, act, selector, wanted) {
    const started = Date.now();
    await act();
    await waitUntil(
      `${name}: ${wanted}`,
      async () => (await status(selector)).includes(wanted),
      60_000,
    );
    timings[name] = Date.now() - started;
  }
  const row = (number) => `.row[aria-rowindex="${number}"]:not(.placeholder)`;
  const rowShown = (number) =>
    waitUntil(`row ${number}`, () => app.run(`return Boolean(document.querySelector('${row(number)}'))`), 30_000);

  await rowShown(1);
  await expectStatus(
    'click row 1',
    async () => app.click(await app.find('css selector', row(1))),
    '.status-selection',
    '1 of 50,000',
  );
  await app.run(`
    const list = document.querySelector('.list-scroll');
    const height = document.querySelector('.row-slot').offsetHeight;
    list.scrollTop = height * 4999 - list.clientHeight / 2;`);
  await rowShown(5000);
  await expectStatus(
    'shift-click row 5000',
    async () => {
      // The panes may still have been settling when the list was scrolled.
      await app.run(`document.querySelector('${row(5000)}').scrollIntoView({ block: 'center' })`);
      await app.shiftClick(await app.find('css selector', row(5000)));
    },
    '.status-selection',
    '5,000 selected',
  );
  await expectStatus('placeholder', async () => {}, '.reader-placeholder', '5,000 messages selected');

  const list = await app.find('css selector', '.list-scroll');
  await expectStatus('star 5000', () => app.type(list, 's'), '.status-stats', '5,000 starred');
  await expectStatus('select all', () => app.type(list, `${CTRL}a${RELEASE}`), '.status-selection', '50,000 selected');
  await expectStatus('mark all read', () => app.type(list, `${SHIFT}i${RELEASE}`), '.status-stats', 'no unread');
  // The rows on screen follow, though they were fetched before.
  await rowShown(5000);
  const stale = await app.run("return document.querySelectorAll('.row.unread, .row[aria-selected=\"false\"]').length");
  if (stale !== 0) throw new Error(`${stale} rows on screen are unread or unselected`);
  // An arrow key leaves the selection from the row the keyboard is on.
  await expectStatus('arrow down', () => app.type(list, ARROW_DOWN), '.status-selection', '5,001 of 50,000');
  console.log(JSON.stringify({ result: 'PASSED', milliseconds: timings }, null, 2));
} finally {
  await app.close();
}
