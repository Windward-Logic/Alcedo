// Screenshot check: draws the front end in a plain browser over the screen
// recorded from the mock engine (src/test/fixtures/standard.json) and saves
// test-screens/01-main.png at the GNOME reference size, 1600x900. A by-eye
// comparison with the GNOME 01-main.png, not a pixel diff.
import { mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const out = fileURLToPath(new URL('../test-screens/', import.meta.url));
// Light only: the recorded mail document was prepared with light colours
// (the real app re-prepares it on SetTheme; see e2e/shot.mjs for dark).
const colorScheme = 'light';
// --right: reading pane beside the list (checked by eye only).
const right = process.argv.includes('--right');
const name = right ? '01-main-right.png' : '01-main.png';
if (right) process.env.VITE_SCREENSHOT_READING_PANE = 'right';

process.env.VITE_SCREENSHOT_FIXTURE = '1';
const server = await createServer({ root, server: { port: 1430, strictPort: true }, logLevel: 'error' });
await server.listen();
const browser = await chromium.launch();
try {
  const page = await browser.newPage({
    viewport: { width: 1600, height: 900 },
    locale: 'en-US',
    timezoneId: 'UTC',
    colorScheme,
  });
  page.on('pageerror', (error) => console.error('page error:', error.message));
  await page.goto('http://localhost:1430/');
  await page.waitForSelector('.row:not(.placeholder)');
  const frame = await page.waitForSelector('iframe.mail-frame');
  await (await frame.contentFrame())?.waitForLoadState('load');
  await mkdir(out, { recursive: true });
  await page.screenshot({ path: out + name });
  console.log('saved', 'test-screens/' + name);
} finally {
  await browser.close();
  await server.close();
}
