// Live appearance (task 5.6) in the real app, on mock data (ALCEDO_MOCK=1 ...
// run-e2e.sh settings-live.mjs). Nothing signs in and nothing is sent.
//
// With a message popped out into its own window, a second one being written
// in the main window (hidden behind the reader) and a message open:
// 1. In Preferences set Dark, the green accent, Application 18, Reader 20 and
//    Editor 20 (Appearance tab) and Compact (General tab).
// 2. The main window and the pop-out both have data-theme dark, the dark
//    window colour, the green accent on a selected row and 18-pixel root text;
//    the reader document has the dark canvas and 20-pixel text; both editor
//    frames have body.dark and 20-pixel text; a list row is the compact
//    height at 18-pixel text; the settings file keeps every value.
// 3. The main menu's "Light" turns both windows light again.
//
// The run starts Light (the file says so), so nothing depends on the headless
// desktop's own theme. Every wait is on what the page, a frame or the file
// shows. The user's own drafts folder is checked to be untouched.
import { readdirSync, readFileSync, statSync, writeFileSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
const settingsFile = join(configDir, 'settings-mock.json');
mkdirSync(configDir, { recursive: true });
// Keys left out keep the demo's defaults (stacked accounts, the reader below).
writeFileSync(
  settingsFile,
  JSON.stringify({
    color_scheme: 'light',
    accent_color: 'default',
    compose_format: 'html',
    list_density: 'comfortable',
    show_message_preview: true,
    application_font_size: 14,
    reader_font_size: 14,
    editor_font_size: 14,
  }),
);
const stored = () => JSON.parse(readFileSync(settingsFile, 'utf8'));

const realDrafts = join(homedir(), '.local', 'share', 'alcedo', 'compose-drafts');
const listing = (dir) => {
  try {
    return readdirSync(dir).map((name) => `${name}:${statSync(join(dir, name)).mtimeMs}`).sort().join(',');
  } catch {
    return 'none';
  }
};
const realBefore = listing(realDrafts);

const PREFS = '.prefs-dialog';
const DARK_WINDOW = 'rgb(34, 34, 38)'; // --window-bg, dark
const LIGHT_WINDOW = 'rgb(250, 250, 251)';
const DARK_VIEW = 'rgb(29, 29, 32)'; // the reader canvas, dark
const GREEN_SELECTED_DARK = 'rgb(36, 59, 43)'; // 25 % of #3a944a over the dark view
const COMPACT_TWO_LINES_AT_18 = Math.round((48 * 18) / 14);

const app = await openApp(application);
const failures = [];
const expect = (what, got, wanted) => {
  if (got !== wanted) failures.push(`${what}: ${JSON.stringify(got)}, wanted ${JSON.stringify(wanted)}`);
};
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  const clickOn = (selector) =>
    waitUntil(`${selector} to take a click`, async () => {
      try {
        await app.click(await element(selector));
        return true;
      } catch (error) {
        if (!/no such element|not interactable|stale element|intercepted/.test(error.message)) throw error;
        return false;
      }
    });
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const subject = () => app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`);
  const isComposing = () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`);
  const isOpen = () => value(`Boolean(document.querySelector('${PREFS}'))`);
  const tabPath = (label) => `//*[contains(@class,"prefs-tabs")]//button[.//span[.="${label}"]]`;
  /** A Preferences tab, once no toast lies over it. */
  const showTab = async (label) => {
    const found = await byXpath(`the ${label} tab`, tabPath(label));
    await waitUntil(`the ${label} tab to be uncovered`, () =>
      value(`(() => {
        const target = document.evaluate('${tabPath(label)}', document, null, 9, null).singleNodeValue;
        const box = target.getBoundingClientRect();
        const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
        return top === target || target.contains(top);
      })()`),
    );
    await app.click(found);
    await waitUntil(`the ${label} tab`, async () =>
      (await value(`document.querySelector('${PREFS} .prefs-tab[aria-selected="true"]')?.textContent ?? ''`)) === label,
    );
  };
  const spinValue = (title) => value(`Number(document.querySelector('${PREFS} input[aria-label="${title}"]')?.value)`);
  const stepTo = async (title, wanted) => {
    while ((await spinValue(title)) < wanted) {
      const before = await spinValue(title);
      await app.click(
        await byXpath(
          `+ of ${title}`,
          `//*[contains(@class,"prefs-spin-row")][.//input[@aria-label="${title}"]]//button[@aria-label="+"]`,
        ),
      );
      await waitUntil(`${title} past ${before}`, async () => (await spinValue(title)) > before);
    }
    expect(`${title} row`, await spinValue(title), wanted);
  };
  const choose = async (rowTitle, option) => {
    await app.click(
      await byXpath(
        `the ${rowTitle} row`,
        `//*[contains(@class,"prefs-dialog")]//button[contains(@class,"choice-button")][.//*[contains(@class,"row-title")][.="${rowTitle}"]]`,
      ),
    );
    await app.click(await byXpath(`${option} in the list`, `//ul[contains(@class,"choice-popover")]//button[.//span[.="${option}"]]`));
  };
  /** What a window's page shows of the look. */
  const look = () =>
    value(`(() => {
      const root = document.documentElement;
      const selected = document.querySelector('.row.selected');
      return {
        theme: root.dataset.theme ?? null,
        window: getComputedStyle(document.getElementById('root')).backgroundColor,
        rootPx: getComputedStyle(root).fontSize,
        accent: getComputedStyle(root).getPropertyValue('--accent').trim(),
        selected: selected ? getComputedStyle(selected).backgroundColor : null,
      };
    })()`);
  /** Run `script` inside the frame `selector` of this window. */
  const inFrame = async (selector, script) => {
    await app.frame(await element(selector));
    try {
      return await value(script);
    } finally {
      await app.topFrame();
    }
  };
  const frameLook = (selector) =>
    inFrame(
      selector,
      `({ dark: document.body.classList.contains('dark'),
          px: getComputedStyle(document.body).fontSize,
          background: getComputedStyle(document.body).backgroundColor })`,
    );

  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  const main = await app.request('GET', '/window');
  expect('the theme at start', (await look()).theme, 'light');

  // A message in a window of its own, in HTML (so it has an editor frame).
  await clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', isComposing);
  await waitUntil('its editor frame', () => value(`Boolean(document.querySelector('.composer:not([hidden]) iframe.editor-frame'))`));
  await app.type(await subject(), 'popped');
  await clickOn('.composer button[aria-label="Open in New Window"]');
  const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await waitUntil('the main window to give the message up', async () => !(await isComposing()));

  // A second message in the main window, then a message opened over it.
  await clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the second composer', isComposing);
  await waitUntil('its editor frame', () => value(`Boolean(document.querySelector('.composer:not([hidden]) iframe.editor-frame'))`));
  await app.type(await subject(), 'inline');
  await clickOn('.row[aria-rowindex="2"]');
  await waitUntil('the reader over the kept message', async () =>
    (await value(`Boolean(document.querySelector('iframe.mail-frame'))`)) && !(await isComposing()),
  );
  if (!(await value(`Boolean(document.querySelector('.composer[hidden] iframe.editor-frame'))`))) {
    failures.push('the inline message was not kept behind the reader');
  }

  // 1. The Appearance and General tabs.
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
  await waitUntil('the Preferences window', isOpen);
  await showTab('Appearance');
  await app.click(await byXpath('Dark', `//*[contains(@class,"prefs-toggles")]//button[.="Dark"]`));
  await waitUntil('the window to turn dark', async () => (await look()).theme === 'dark');
  // The chosen segment stands out lighter than its group in dark, as in
  // libadwaita, instead of sinking to the darker view colour.
  const lift = await value(`(() => {
    const grey = (colour, under) => {
      const [r, g, b, a = 1] = colour.match(/[\\d.]+/g).map(Number);
      return ((r + g + b) / 3) * a + under * (1 - a);
    };
    const group = document.querySelector('.prefs-toggles');
    const chosen = group.querySelector('button[aria-pressed="true"]');
    const groupGrey = grey(getComputedStyle(group).backgroundColor, 40);
    return grey(getComputedStyle(chosen).backgroundColor, groupGrey) - groupGrey;
  })()`);
  expect('the chosen Dark segment lighter than its group', lift > 20, true);
  await clickOn(`${PREFS} .prefs-swatch[aria-label="Green"]`);
  await waitUntil('the green accent', async () => (await look()).accent === '#3a944a');
  await stepTo('Application', 18);
  await stepTo('Reader', 20);
  await stepTo('Editor', 20);
  await showTab('General');
  await choose('List density', 'Compact');
  await waitUntil('the file to keep it all', () => {
    const file = stored();
    return (
      file.color_scheme === 'dark' &&
      file.accent_color === 'green' &&
      file.application_font_size === 18 &&
      file.reader_font_size === 20 &&
      file.editor_font_size === 20 &&
      file.list_density === 'compact'
    );
  });
  await app.click(await element(`${PREFS} .round-close`));
  await waitUntil('Preferences to close', async () => !(await isOpen()));

  // 2. The main window.
  const shown = await look();
  expect('main theme', shown.theme, 'dark');
  expect('main window colour', shown.window, DARK_WINDOW);
  expect('main root text', shown.rootPx, '18px');
  expect('main selected row', shown.selected, GREEN_SELECTED_DARK);
  expect(
    'a list row',
    await value(`Math.round(document.querySelector('.row:not(.placeholder)').getBoundingClientRect().height)`),
    COMPACT_TWO_LINES_AT_18,
  );
  const reader = await waitUntil('the reader document in the new look', async () => {
    try {
      const frame = await frameLook('iframe.mail-frame');
      return frame.px === '20px' && frame.background === DARK_VIEW ? frame : null;
    } catch (error) {
      if (/no such element|stale element|no such frame/.test(error.message)) return null;
      throw error;
    }
  });
  console.log('reader', JSON.stringify(reader));
  const hidden = await waitUntil('the kept message\'s editor frame', async () => {
    const frame = await frameLook('.composer[hidden] iframe.editor-frame');
    return frame.dark && frame.px === '20px' ? frame : null;
  });
  console.log('main editor', JSON.stringify(hidden));

  // The pop-out.
  await app.request('POST', '/window', { handle: own });
  await waitUntil('the pop-out turned dark', async () => (await look()).theme === 'dark');
  const popped = await look();
  expect('pop-out window colour', popped.window, DARK_WINDOW);
  expect('pop-out root text', popped.rootPx, '18px');
  expect('pop-out accent', popped.accent, '#3a944a');
  const poppedEditor = await waitUntil('the pop-out editor frame', async () => {
    const frame = await frameLook('iframe.editor-frame');
    return frame.dark && frame.px === '20px' ? frame : null;
  });
  console.log('pop-out editor', JSON.stringify(poppedEditor));

  // 3. The main menu's Light: both windows.
  await app.request('POST', '/window', { handle: main });
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Light in the main menu', `//button[@role="menuitemradio"][.//*[contains(@class,"menu-label")][.="Light"]]`));
  await waitUntil('the main window light', async () => (await look()).theme === 'light');
  expect('main window colour, light', (await look()).window, LIGHT_WINDOW);
  await app.request('POST', '/window', { handle: own });
  await waitUntil('the pop-out light', async () => (await look()).theme === 'light');
  await waitUntil('the pop-out editor light', async () => !(await frameLook('iframe.editor-frame')).dark);
  expect('the file', stored().color_scheme, 'light');
} finally {
  await app.close();
}
if (listing(realDrafts) !== realBefore) failures.push('the real drafts folder changed');
if (failures.length) {
  console.error(failures.join('\n'));
  process.exit(1);
}
console.log('PASSED');
