// The selection bar in the real app on mock data: select three rows, and the
// bar over the list says "3 selected"; its read and star buttons flip all of
// them (and show it), Select All takes every row, Archive and Delete act on
// the selection. With a path as the third argument it also saves a
// screenshot of the bar. Run with ALCEDO_MOCK=1 ... run-e2e.sh selection-bar.mjs [OUT.png].
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, , out] = process.argv.slice(2);

// The mock run's layout (settings_store::mock_defaults), written before the
// app starts so the window is the 1600×900 the GNOME captures use.
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({ reading_pane: 'bottom', folder_pane_accounts: 'stacked', window_width: 1600, window_height: 900 }),
);

const app = await openApp(application);
try {
  // The headless shell opens the window small; the GNOME captures are 1600×900.
  await app.request('POST', '/window/rect', { width: 1600, height: 900 });
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const attribute = (selector, name) =>
    app.run(`return document.querySelector('${selector}')?.getAttribute('${name}') ?? null`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const attributeIs = (selector, name, wanted) =>
    waitUntil(`${selector} ${name} to be ${wanted}`, async () => (await attribute(selector, name)) === wanted);
  // A refused click did nothing (the element moved or was drawn again as the
  // layout settled), so it is tried again until it is taken.
  const untilTaken = (what, act) =>
    waitUntil(what, async () => {
      try {
        await act();
        return true;
      } catch (error) {
        if (/not interactable|out of bounds|no such element|stale element/.test(String(error))) return false;
        throw error;
      }
    });
  // Each try scrolls the target into view first: the list may show only a few
  // rows above the reader (as for row 3 below).
  const clickOn = (selector) =>
    untilTaken(`${selector} to take the click`, async () => {
      await app.run(`document.querySelector('${selector}')?.scrollIntoView({ block: 'center' })`);
      await app.click(await app.find('css selector', selector));
    });
  const row = (number) => `.row[aria-rowindex="${number}"]:not(.placeholder)`;
  const shown = (selector) =>
    waitUntil(selector, () => app.run(`return Boolean(document.querySelector('${selector}'))`), 30_000);
  const gone = (selector) =>
    waitUntil(`${selector} to go`, async () => !(await app.run(`return Boolean(document.querySelector('${selector}'))`)));
  const button = (name) =>
    name === 'Select All' ? '.selection-bar .sel-label' : `.selection-bar [aria-label="${name}"]`;
  const rowCount = async () =>
    Number(await app.run(`return document.querySelector('.message-list')?.getAttribute('aria-rowcount') ?? 'NaN'`));
  const selectThree = async () => {
    await clickOn(row(1));
    await gone('.selection-bar');
    // Row 3 may be out of the view while the first click opens the reader and
    // the pane is resized, so each try scrolls to it first.
    await untilTaken(`${row(3)} to take the shift-click`, async () => {
      await app.run(`document.querySelector('${row(3)}')?.scrollIntoView({ block: 'center' })`);
      await app.shiftClick(await app.find('css selector', row(3)));
    });
    await textIs('.selection-count', '3 selected');
  };

  await shown(row(1));
  const total = await rowCount();

  // One row selected: no bar.
  await clickOn(row(1));
  if (await app.run("return Boolean(document.querySelector('.selection-bar'))")) {
    throw new Error('the bar shows for one selected row');
  }

  // Three rows: the bar with its count and five buttons.
  await selectThree();
  const buttons = await app.run(`return [...document.querySelectorAll('.selection-bar button')].map((b) => b.getAttribute('aria-label') ?? b.textContent)`);
  const wantedButtons = ['Mark as Read', 'Star', 'Archive', 'Delete', 'Select All'];
  if (JSON.stringify(buttons) !== JSON.stringify(wantedButtons)) {
    throw new Error(`the bar has ${JSON.stringify(buttons)}`);
  }
  if (out) {
    await pause(500);
    writeFileSync(out, Buffer.from(await app.screenshot(), 'base64'));
    console.log('saved', out);
  }

  // Star: one of the three (the demo's HTML sample) has a star, so the button is half
  // pressed; Star gives all three one, the button turns on and offers Unstar; again takes them off.
  await attributeIs(button('Star'), 'aria-pressed', 'mixed');
  await clickOn(button('Star'));
  await attributeIs(button('Unstar'), 'aria-pressed', 'true');
  await clickOn(button('Unstar'));
  await attributeIs(button('Star'), 'aria-pressed', 'false');

  // Read: mixed to all read, then all unread.
  await attributeIs(button('Mark as Read'), 'aria-pressed', 'mixed');
  await clickOn(button('Mark as Read'));
  await attributeIs(button('Mark as Unread'), 'aria-pressed', 'true');
  await clickOn(button('Mark as Unread'));
  await attributeIs(button('Mark as Read'), 'aria-pressed', 'false');

  // Select All: every row, and the button has nothing left to do.
  await clickOn(button('Select All'));
  await textIs('.selection-count', `${total} selected`);
  await waitUntil('Select All to be used up', async () =>
    app.run(`return document.querySelector('.selection-bar .sel-label').disabled`),
  );

  // Archive: the demo accounts have no Archive folder, so the action says so
  // and the rows stay (it is the action's own answer, not a click that did nothing).
  await selectThree();
  await clickOn(button('Archive'));
  await textIs('.toast-text', 'No Archive folder on this account');
  if ((await rowCount()) !== total) throw new Error('Archive without a folder took rows away');

  // Delete three rows: a toast says where they went and the bar goes with the selection.
  await clickOn(button('Delete'));
  await textIs('.toast-text', 'Moved 3 messages to Trash.');
  await waitUntil(`${total - 3} rows`, async () => (await rowCount()) === total - 3);
  await gone('.selection-bar');
  console.log(JSON.stringify({ result: 'PASSED', total }));
} finally {
  await app.close();
}
