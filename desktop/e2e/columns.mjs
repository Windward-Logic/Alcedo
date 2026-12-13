// Columns and sort in the real app, on ALCEDO_MOCK=large (50,000 rows) with the
// reading pane on the right: sort by sender, hide Size from the header menu,
// drag Date in front of From and widen From; restart and check all of it came
// back. Then 900 px wide and as narrow as the window goes: every column stays,
// Subject keeps its minimum and the list scrolls sideways, and the Columns
// button shows and hides columns, which a restart keeps. Run with
// ALCEDO_MOCK=large ... run-e2e.sh columns.mjs.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
// Settings the run starts from: the reading pane beside the list, in a
// window smaller than the 1600x900 screen (a key left out takes the demo's
// default, which is the screen's size).
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({ reading_pane: 'right', folder_pane_accounts: 'stacked', window_width: 1280, window_height: 800 }),
);

const header = (id) => `.list-header .col-${id}`;
/** Small enough that the subject still has room to give. */
const WIDEN = 30;
/** Wide enough for every column, but inside the 1600x900 screen: a window
 * that fills it opens maximised from then on and cannot be resized. */
const WIDE = 1560;
/** The smallest window the app allows. */
const NARROWEST = 640;
/** Subject's minimum, from the column table. */
const SUBJECT_MIN = 120;

/** What the header and the first rows show. */
const screen = (app) =>
  app.run(`
    const cells = [...document.querySelectorAll('.list-header [role="columnheader"]')];
    const width = (selector) => Math.round(document.querySelector(selector)?.getBoundingClientRect().width ?? 0);
    const reader = document.querySelector('.reader');
    const rows = document.querySelector('.list-scroll');
    const button = document.querySelector('.columns-button')?.getBoundingClientRect();
    return {
      window: window.innerWidth,
      columns: cells.map((c) => c.className.match(/col-([a-z-]+)/)[1]),
      sorted: cells.filter((c) => c.ariaSort || c.getAttribute('aria-sort'))
        .map((c) => c.getAttribute('aria-label') + ' ' + c.getAttribute('aria-sort')),
      from: width('.list-header .col-from'),
      subject: width('.list-header .col-subject'),
      senders: [...document.querySelectorAll('.row .col-from')].map((c) => c.textContent),
      readerOverflow: reader ? reader.scrollWidth - reader.clientWidth : 0,
      // How far the list can scroll sideways.
      hidden: rows.scrollWidth - rows.clientWidth,
      hasButton: Boolean(button) && button.width > 0 && button.left >= 0 && button.right <= window.innerWidth,
    };`);

/** Scrolls the rows to their far end and measures how far each header is from
 * the cells under it. */
async function misalignment(app) {
  await app.run("const rows = document.querySelector('.list-scroll'); rows.scrollLeft = rows.scrollWidth;");
  // The header follows on the rows' scroll event.
  await pause(300);
  return app.run(`
    const row = document.querySelector('.row:not(.placeholder)');
    const gaps = [...document.querySelectorAll('.list-header [role="columnheader"]')].map((header) => {
      const id = header.className.match(/col-([a-z-]+)/)[0];
      return Math.abs(header.getBoundingClientRect().left - row.querySelector('.' + id).getBoundingClientRect().left);
    });
    return Math.max(...gaps);`);
}

/** The column menu from the header's button, and one of its switches. */
async function toggleColumn(app, label) {
  await app.click(await app.find('css selector', '.columns-button'));
  const place = await waitUntil(`the column menu with ${label}`, () =>
    app.run(`return [...document.querySelectorAll('[role="menuitemcheckbox"]')]
      .findIndex((i) => i.textContent.endsWith(${JSON.stringify(label)})) + 1`),
  );
  await app.click(await app.find('css selector', `.menu [role="menuitemcheckbox"]:nth-of-type(${place})`));
  await waitUntil('the menu to close', async () => !(await app.run("return document.querySelector('.menu') !== null")));
}

const rowsShown = (app) =>
  waitUntil('rows', () => app.run("return document.querySelectorAll('.row:not(.placeholder)').length > 0"), 30_000);

/** The headless compositor ignores the saved size and gives the window its own,
 * sometimes late enough to undo a resize. Ask again until the size holds. */
async function sizeWindow(app, width) {
  let timesHeld = 0;
  await waitUntil(
    `a ${width} px window that stays`,
    async () => {
      if ((await app.run('return window.innerWidth')) === width) {
        timesHeld += 1;
      } else {
        timesHeld = 0;
        await app.request('POST', '/window/rect', { width, height: 700 });
      }
      await pause(1000);
      return timesHeld >= 3;
    },
    30_000,
  );
}

/** Start the app `width` pixels wide, wait for the list, run `check`, and close
 * it again. */
async function withApp(width, check) {
  const app = await openApp(application);
  try {
    await rowsShown(app);
    await sizeWindow(app, width);
    await check(app);
    // Settings are written in the background.
    await pause(500);
  } finally {
    await app.close();
  }
}

const expect = (what, holds, seen) => {
  if (!holds) throw new Error(`${what}: ${JSON.stringify(seen)}`);
};
const isSorted = (values) => values.every((value, i) => i === 0 || values[i - 1].toLowerCase() <= value.toLowerCase());

const result = {};
let before;

await withApp(WIDE, async (app) => {
  const start = await screen(app);
  expect('all default columns in a wide list', start.columns.join() === 'unread,from,subject,attachments,star,size,date', start);

  const started = Date.now();
  await app.click(await app.find('css selector', `${header('from')} .header-button`));
  await waitUntil('rows in sender order', async () => {
    const now = await screen(app);
    return now.sorted.join() === 'From ascending' && now.senders.length > 0 && isSorted(now.senders);
  });
  result.sortBySenderMs = Date.now() - started;

  // A WebDriver right-click also sends a left click here, so ask for the menu
  // the way the webview does for a real one.
  await app.run(`
    document.querySelector('${header('subject')}').dispatchEvent(
      new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 700, clientY: 20 }),
    );`);
  const size = await waitUntil('the column menu', () =>
    app.run(`return [...document.querySelectorAll('[role="menuitemcheckbox"]')].findIndex((i) => i.textContent.endsWith('Size')) + 1`),
  );
  await app.click(await app.find('css selector', `.menu [role="menuitemcheckbox"]:nth-of-type(${size})`));
  await waitUntil('no Size column', async () => !(await screen(app)).columns.includes('size'));

  // WebDriver cannot drive the browser's own drag, so fire its events.
  const taken = await app.run(`
    const data = new DataTransfer();
    const fire = (selector, type) => {
      const event = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data });
      return !document.querySelector(selector).dispatchEvent(event);
    };
    fire('${header('date')}', 'dragstart');
    const taken = fire('${header('from')}', 'dragover');
    fire('${header('from')}', 'drop');
    return taken;`);
  expect('the header takes the drag', taken, taken);
  await waitUntil('Date in front of From', async () => (await screen(app)).columns.slice(1, 3).join() === 'date,from');

  expect('the menu did not sort', (await screen(app)).sorted.join() === 'From ascending', await screen(app));

  const { from } = await screen(app);
  const handle = await app.find('css selector', `${header('from')} .resize-handle`);
  await app.request('POST', '/actions', {
    actions: [
      {
        type: 'pointer',
        id: 'mouse',
        actions: [
          { type: 'pointerMove', origin: { 'element-6066-11e4-a52e-4f735466cecf': handle }, x: 0, y: 0 },
          { type: 'pointerDown', button: 0 },
          { type: 'pointerMove', origin: 'pointer', x: WIDEN, y: 0, duration: 100 },
          { type: 'pointerUp', button: 0 },
        ],
      },
    ],
  });
  await waitUntil('a wider From', async () => (await screen(app)).from === from + WIDEN);
  // The release must not count as a click on the header.
  await pause(500);
  before = await screen(app);
  expect('still sorted ascending', before.sorted.join() === 'From ascending', before);
});

await withApp(WIDE, async (app) => {
  const after = await screen(app);
  expect('columns after a restart', after.columns.join() === before.columns.join(), after);
  expect('sort after a restart', after.sorted.join() === 'From ascending' && isSorted(after.senders), after);
  expect('width after a restart', after.from === before.from, { after: after.from, before: before.from });
  result.restart = { columns: after.columns, sorted: after.sorted, fromWidth: after.from };
});

/** Every column is there, Subject has its minimum, the list scrolls sideways
 * with the header over its cells, and the Columns button is on screen. */
async function checkNarrow(app, width, columns) {
  const narrow = await screen(app);
  expect(`a ${width} px window`, narrow.window === width, narrow.window);
  expect('no column is left out', narrow.columns.join() === columns.join(), narrow);
  expect('Subject keeps its minimum', narrow.subject >= SUBJECT_MIN, narrow);
  expect('the list scrolls sideways', narrow.hidden > 0, narrow);
  expect('the Columns button is on screen', narrow.hasButton, narrow);
  expect('the reader fits', narrow.readerOverflow <= 0, narrow);
  const gap = await misalignment(app);
  expect('the header stays over its cells when scrolled', gap <= 1, gap);
  result[`at${width}`] = { columns: narrow.columns, subjectWidth: narrow.subject, hiddenPx: narrow.hidden };
}

let chosen;

await withApp(900, async (app) => {
  await checkNarrow(app, 900, before.columns);
  if (process.env.E2E_SCREENSHOT) {
    await app.run("document.querySelector('.list-scroll').scrollLeft = 0;");
    await pause(300);
    writeFileSync(process.env.E2E_SCREENSHOT, Buffer.from(await app.screenshot(), 'base64'));
  }
});

await withApp(NARROWEST, async (app) => {
  await checkNarrow(app, NARROWEST, before.columns);
  await toggleColumn(app, 'Size');
  await waitUntil('Size back', async () => (await screen(app)).columns.includes('size'));
  await toggleColumn(app, 'Starred');
  await waitUntil('no Starred column', async () => !(await screen(app)).columns.includes('star'));
  chosen = (await screen(app)).columns;
});

await withApp(900, async (app) => {
  const after = await screen(app);
  expect("the button's choices after a restart", after.columns.join() === chosen.join(), after);
});

console.log(JSON.stringify({ result: 'PASSED', ...result }, null, 2));
