// The list's header bar, the rows' drag handle and the icons over the message,
// in the real app on mock data (ALCEDO_MOCK=1 ... run-e2e.sh header-bar.mjs
// [FOLDER FOR SCREENSHOTS]).
//
// 1. The search field leaves room to grab the window on both sides, and
//    nothing in the bar overlaps, at the usual size and the smallest. The
//    suggestions open under the field, as wide as it is.
// 2. Hide Folders takes the pane away and moves the main menu to the list's
//    header, where its menu opens; Show Folders gives it back.
// 3. View Options opens under its button.
// 4. The selected row shows its drag handle, in a narrow list too.
// 5. Star and Delete act on the open message, and their menus stay in the window.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, , shots] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
mkdirSync(configDir, { recursive: true });
writeFileSync(join(configDir, 'settings-mock.json'), JSON.stringify({ window_width: 1100, window_height: 800 }));

/** The room a hand needs to grab the bar by, on each side of the field. */
const GRAB_PX = 40;

const app = await openApp(application);
const failures = [];
const check = (what, ok, detail) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};
try {
  const value = (expression) => app.run(`return ${expression}`);
  const named = (label) => `button[aria-label="${label}"]`;
  const press = async (selector) => app.click(await app.find('css selector', selector));
  const shown = (selector) => value(`Boolean(document.querySelector(${JSON.stringify(selector)}))`);
  const box = (selector) => value(`(({ left, right, top, bottom }) => ({ left, right, top, bottom }))(document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect())`);
  const shot = async (name) => {
    if (!shots) return;
    await pause(400);
    writeFileSync(join(shots, `${name}.png`), Buffer.from(await app.screenshot(), 'base64'));
  };
  const closeMenu = async () => {
    await app.run(`document.querySelector('.menu').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await waitUntil('the menu gone', async () => !(await shown('.menu')));
  };
  /** The bar's buttons and field, left to right, and the free room around the field. */
  const bar = () => value(`(() => {
    const boxes = [...document.querySelectorAll('.search-row button:not(.search-clear), .search-row .search-field')].map((e) => [e.ariaLabel ?? 'field', e.getBoundingClientRect()]);
    const at = boxes.findIndex(([name]) => name === 'field');
    return {
      overlaps: boxes.slice(1).filter(([, b], i) => b.left < boxes[i][1].right - 0.5).map(([name]) => name),
      end: boxes.at(-1)[1].right,
      before: boxes[at][1].left - boxes[at - 1][1].right,
      after: boxes[at + 1][1].left - boxes[at][1].right,
    };
  })()`);

  await waitUntil('the open mail', () => shown('iframe.mail-frame'), 30_000);
  await waitUntil('the window buttons', () => shown('.window-buttons button'));
  const usual = await bar();
  check('there is room to grab the bar', usual.before + usual.after >= 2 * GRAB_PX, usual);
  check('nothing in the bar overlaps', usual.overlaps.length === 0, usual);
  await shot('main');

  /** Opens the suggestions, says where they and the field stand, and closes them. */
  const suggestions = async (name) => {
    await app.type(await app.find('css selector', '.search-field input'), 'is:');
    await waitUntil('the suggestions', () => shown('.search-suggestions'));
    const at = { list: await box('.search-suggestions'), field: await box('.search-field'), window: await value('window.innerWidth') };
    await shot(name);
    await press('.search-clear');
    await waitUntil('the suggestions gone', async () => !(await shown('.search-suggestions')));
    return at;
  };
  const wide = await suggestions('suggestions');
  check(
    'the suggestions line up with the field',
    Math.abs(wide.list.left - wide.field.left) < 2 && Math.abs(wide.list.right - wide.field.right) < 2,
    wide,
  );

  const checkHandle = async (where) => {
    const opacity = await value(`Number(getComputedStyle(document.querySelector('.row.selected .gutter .icon')).opacity)`);
    const at = { opacity, icon: await box('.row.selected .gutter .icon'), list: await box('.list-scroll') };
    check(`the selected row shows its drag handle ${where}`, opacity > 0.5 && at.icon.left >= at.list.left && at.icon.right <= at.list.right, at);
  };
  await checkHandle('at the usual size');

  await press(named('View Options'));
  await waitUntil('View Options', () => shown('.menu'));
  const menu = await box('.menu');
  const opener = await box(named('View Options'));
  check('View Options opens under its button', Math.abs(menu.top - opener.bottom) < 12 && menu.left <= opener.right, { menu, opener });
  await shot('view-options');
  await closeMenu();

  await press('.reader-options-button');
  await waitUntil('Message Options', () => shown('.reader-options-list'));
  await shot('message-options');
  check('Message Options stays in the window', (await box('.reader-options-list')).right <= (await value('window.innerWidth')), await box('.reader-options-list'));
  await press('.reader-options-button');
  await press('.reaction-add');
  await waitUntil('the reaction picker', () => shown('.reaction-picker'));
  await shot('reactions');
  const picker = await box('.reaction-picker');
  check('the reaction picker stays in the window', picker.left >= 0 && picker.right <= (await value('window.innerWidth')), picker);
  await press('.reaction-dismiss');

  await press(named('Hide Folders'));
  await waitUntil('the folders gone', async () => !(await shown('.folder-pane')));
  await shot('folders-hidden');
  await press('.search-row [data-menu-button]');
  await waitUntil('the main menu', () => shown('.menu'));
  check('the main menu opens from the list header', true);
  await closeMenu();
  await press(named('Show Folders'));
  await waitUntil('the folders back', () => shown('.folder-pane'));

  const pressed = () => value(`document.querySelector('.reader-actions .sel-toggle').getAttribute('aria-pressed')`);
  const before = await pressed();
  await press('.reader-actions .sel-toggle');
  await waitUntil('the star to change', async () => (await pressed()) !== before);
  await shot('starred');
  const subject = () => value(`document.querySelector('.reader-subject')?.textContent ?? ''`);
  const opened = await subject();
  await press('.reader-actions button[aria-label="Delete"]');
  await waitUntil('the next message', async () => (await subject()) !== opened);

  await app.request('POST', '/window/rect', { width: 640, height: 600 });
  await waitUntil('the smallest window', async () => (await value('window.innerWidth')) <= 700);
  const narrow = await bar();
  check('the narrow bar stays in the window', narrow.end <= (await value('window.innerWidth')), narrow);
  check('nothing in the narrow bar overlaps', narrow.overlaps.length === 0, narrow);
  const reader = await value(`(({ scrollWidth, clientWidth }) => ({ scrollWidth, clientWidth }))(document.querySelector('.reader'))`);
  check('the buttons over the message wrap rather than run out of it', reader.scrollWidth <= reader.clientWidth, reader);
  await checkHandle('in a narrow list');
  await shot('narrow');
  const squeezed = await suggestions('narrow-suggestions');
  const list = await box('.search');
  check('the suggestions stay over the narrow list', squeezed.list.left >= list.left && squeezed.list.right <= list.right, { squeezed, list });
} finally {
  await app.close();
}
if (failures.length) {
  console.error(failures.join('\n'));
  process.exit(1);
}
console.log('PASSED');
