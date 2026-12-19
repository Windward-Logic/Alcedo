// The window buttons the page draws on Linux, in the real app on mock data
// (ALCEDO_MOCK=1 ... run-e2e.sh title-bar.mjs): the desktop draws no bar, so
// these are the only ones.
//
// 1. Minimize, Maximize and Close are in the main window's top row.
//    They stay inside the window at its smallest width.
// 2. Maximize fills the screen and squares the corners, and its button turns
//    into Restore, which gives the size and the round corners back.
// 3. A composer window has the buttons too, and Close goes through its own
//    close rules: the empty message's window goes, the main one stays.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
// Well inside the 1600x900 screen: the shell maximizes a window that fills it.
mkdirSync(configDir, { recursive: true });
writeFileSync(join(configDir, 'settings-mock.json'), JSON.stringify({ window_width: 1100, window_height: 700 }));

const app = await openApp(application);
const failures = [];
try {
  const value = (expression) => app.run(`return ${expression}`);
  const press = async (label) => app.click(await app.find('css selector', `.window-buttons button[aria-label="${label}"]`));
  const labels = () => value(`Array.from(document.querySelectorAll('.window-buttons button')).map((button) => button.ariaLabel).join()`);
  const look = () => value('`${window.innerWidth}x${window.innerHeight} ${document.documentElement.dataset.frame}`');

  await waitUntil('the window buttons', labels, 30_000);
  if ((await labels()) !== 'Minimize,Maximize,Close window') failures.push(`the buttons: ${await labels()}`);

  const closeEnd = () => value(`document.querySelector('.window-buttons button:last-child').getBoundingClientRect().right`);
  await app.request('POST', '/window/rect', { width: 640, height: 480 });
  const narrow = await waitUntil('the smallest window', async () => ((await value('window.innerWidth')) <= 700 ? await value('window.innerWidth') : null));
  if ((await closeEnd()) > narrow) failures.push(`Close ends at ${await closeEnd()} in a window ${narrow} wide`);
  await app.request('POST', '/window/rect', { width: 1100, height: 700 });
  await waitUntil('the window wide again', async () => (await value('window.innerWidth')) >= 1000);

  const before = await look();
  if (!before.endsWith('rounded')) failures.push(`a floating window: ${before}`);
  await press('Maximize');
  await waitUntil('the maximized window', async () => (await look()).endsWith('square') && (await labels()).includes('Restore'));
  await press('Restore');
  await waitUntil(`the window back at ${before}`, async () => (await look()) === before);

  const main = await app.request('GET', '/window');
  await app.click(await app.find('css selector', '.rail-button[aria-label="Compose"]'));
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await app.click(await app.find('css selector', '.composer button[aria-label="Open in New Window"]'));
  const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await app.request('POST', '/window', { handle: own });
  await waitUntil('its window buttons', labels);
  await press('Close window');
  await waitUntil('the composer window gone', async () => !(await app.windows()).includes(own));
  await app.request('POST', '/window', { handle: main });
  if (!(await labels())) failures.push('the main window went with the composer');
} finally {
  await app.close();
}
if (failures.length) {
  console.error(failures.join('\n'));
  process.exit(1);
}
console.log('PASSED');
