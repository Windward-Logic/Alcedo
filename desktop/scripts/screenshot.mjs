// Screenshot check: draws the front end in a plain browser over the screens
// recorded from the mock engine (src/test/fixtures/standard.json) and saves
// test-screens/01-main.png, 03-main-menu.png, 04-view-menu.png,
// 23-command-palette.png, 24-row-menu.png, 25-folder-menu.png, 26-search.png,
// 26-search-suggestions.png,
// 35-conversations.png, 36-move-picker.png, 37-folder-editor.png,
// 38-toast-undo.png, 39-activity-log.png, 40-column-picker.png and 41-multi-select.png at the GNOME reference size, 1600x900. A by-eye comparison with the GNOME captures of the same names, not a
// pixel diff.
import { mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const out = fileURLToPath(new URL('../test-screens/', import.meta.url));
// Light only: the recorded mail document was prepared with light colours
// (the real app re-prepares it on SetTheme; see e2e/shot.mjs for dark).
const colorScheme = 'light';
// --right: reading pane beside the list (checked by eye only), also 900 px
// wide, where the list scrolls sideways.
const right = process.argv.includes('--right');
/** Waits for what each screen shows last: the open mail, or the placeholder. */
async function openMailShown(page) {
  const frame = await page.waitForSelector('iframe.mail-frame');
  await (await frame.contentFrame())?.waitForLoadState('load');
}

async function toastShown(page) {
  await openMailShown(page);
  await page.waitForSelector('.toast-button');
}

async function pickerShown(page) {
  await openMailShown(page);
  await page.waitForSelector('.picker-row');
}

/** Right-clicks the third row where GNOME's capture has the pointer. */
async function rowMenuShown(page) {
  await openMailShown(page);
  await page.mouse.click(365, 258, { button: 'right' });
  await page.waitForSelector('.menu');
}

/** Right-clicks the first account's inbox, as GNOME's capture does. */
async function folderMenuShown(page) {
  await openMailShown(page);
  await page.mouse.click(89, 118, { button: 'right' });
  await page.waitForSelector('.menu');
}

/** Right-clicks the Subject header where GNOME's capture has the pointer. */
async function columnMenuShown(page) {
  await openMailShown(page);
  await page.mouse.click(724, 59, { button: 'right' });
  await page.waitForSelector('.menu');
}

async function mainMenuShown(page) {
  await openMailShown(page);
  await page.getByRole('button', { name: 'Main Menu' }).click();
  await page.waitForSelector('.menu');
}

async function viewMenuShown(page) {
  await mainMenuShown(page);
  await page.getByRole('menuitem', { name: 'View' }).click();
  await page.waitForSelector('.menu-back');
}

async function paletteShown(page) {
  await openMailShown(page);
  await page.waitForSelector('.palette [role=option]');
}

async function activityShown(page) {
  await openMailShown(page);
  await page.waitForSelector('.activity .activity-row');
}

async function folderEditorShown(page) {
  await openMailShown(page);
  await page.waitForSelector('.folder-editor .picker-row');
}

async function suggestionsShown(page) {
  await openMailShown(page);
  await page.locator('.search-field input').click();
  await page.keyboard.press('End');
  await page.keyboard.type(' is:');
  await page.waitForSelector('.search-suggestions [role=option]');
}

const shots = right
  ? [
      { name: '01-main-right.png', query: '', ready: openMailShown },
      { name: '01-main-right-900.png', query: '', ready: openMailShown, width: 900 },
    ]
  : [
      { name: '01-main.png', query: '', ready: openMailShown },
      { name: '03-main-menu.png', query: '?shot=main-menu', ready: mainMenuShown },
      { name: '04-view-menu.png', query: '?shot=main-menu', ready: viewMenuShown },
      { name: '23-command-palette.png', query: '?shot=palette', ready: paletteShown },
      { name: '41-multi-select.png', query: '?shot=multi', ready: (page) => page.waitForSelector('.reader-placeholder') },
      { name: '38-toast-undo.png', query: '?shot=toast', ready: toastShown },
      { name: '39-activity-log.png', query: '?shot=activity', ready: activityShown },
      { name: '35-conversations.png', query: '?shot=conversations', ready: openMailShown },
      { name: '36-move-picker.png', query: '?shot=picker', ready: pickerShown },
      { name: '24-row-menu.png', query: '?shot=menu', ready: rowMenuShown },
      { name: '25-folder-menu.png', query: '?shot=folder-menu', ready: folderMenuShown },
      { name: '37-folder-editor.png', query: '?shot=folder-editor', ready: folderEditorShown },
      { name: '40-column-picker.png', query: '?shot=columns', ready: columnMenuShown },
      { name: '26-search.png', query: '?shot=search', ready: openMailShown },
      { name: '26-search-suggestions.png', query: '?shot=search', ready: suggestionsShown },
    ];
if (right) process.env.VITE_SCREENSHOT_READING_PANE = 'right';

process.env.VITE_SCREENSHOT_FIXTURE = '1';
const server = await createServer({ root, server: { port: 1430, strictPort: true }, logLevel: 'error' });
await server.listen();
const browser = await chromium.launch();
try {
  await mkdir(out, { recursive: true });
  for (const { name, query, ready, width = 1600 } of shots) {
    const page = await browser.newPage({
      viewport: { width, height: 900 },
      locale: 'en-US',
      timezoneId: 'UTC',
      colorScheme,
    });
    page.on('pageerror', (error) => console.error('page error:', error.message));
    await page.goto('http://localhost:1430/' + query);
    await page.waitForSelector('.row:not(.placeholder)');
    await ready(page);
    await page.screenshot({ path: out + name });
    console.log('saved', 'test-screens/' + name);
    await page.close();
  }
} finally {
  await browser.close();
  await server.close();
}
