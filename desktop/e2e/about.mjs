// About in the real app on mock data (task 5.11a): open it from the main menu,
// check the name and the version (the desktop crate's), open the Legal page,
// press the licence link (the stubbed opener writes the address to
// E2E_OPENED_LOG, so no real browser starts), open "Third-Party Licenses" (a
// notice file put beside the debug binary, which is its resource folder; shown
// as text in a sandboxed frame), go back and close the dialog.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh about.mjs.
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const cargo = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../src-tauri/Cargo.toml'), 'utf8');
const version = /^version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1];
if (!version) throw new Error('no version in the desktop crate');
const opened = () => readFileSync(process.env.E2E_OPENED_LOG, 'utf8').split('\n').filter(Boolean);

// In a cargo target folder the resource folder is the binary's own folder.
const noticeFile = join(dirname(application), 'THIRD-PARTY-LICENSES.txt');
writeFileSync(noticeFile, 'e2e-notice-text <script>window.alert(1)</script> <img src=x onerror=alert(2)>\n');

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const isOpen = () => value(`document.querySelector('.about-dialog') !== null`);

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);
  await app.click(await app.find('css selector', 'button[aria-label="Main Menu"]'));
  await app.click(await waitUntil('About in the main menu', () => app.find('xpath', menuItem('About')).catch(() => null)));

  await waitUntil('the About dialog', isOpen);
  if ((await text('.about-name')) !== 'Alcedo') throw new Error(`name: ${await text('.about-name')}`);
  await waitUntil('the version', async () => (await text('.about-version')) === version);
  if ((await value(`document.querySelector('.about-icon')?.naturalWidth ?? 0`)) === 0) throw new Error('the icon did not load');

  // The Legal page and its link.
  await app.click(await app.find('css selector', '.about-row'));
  await waitUntil('the licence', async () => (await text('.about-legal a')) === 'GPL-3.0-or-later');
  const before = opened().length;
  await app.click(await app.find('css selector', '.about-legal a'));
  await waitUntil('the opener to be asked', async () => opened().length === before + 1);
  const address = opened().at(-1);
  if (!address.includes('https://www.gnu.org/licenses/gpl-3.0.html')) throw new Error(`opened ${address}`);
  if ((await app.url()).includes('gnu.org')) throw new Error('the app window itself went to the licence');

  // The notice: a row on the Legal page, a text/plain page in a frame that can run nothing.
  const row = '.about-legal .about-row';
  await waitUntil('the notice row', async () => (await text(`${row} span`)) === 'Third-Party Licenses');
  await app.click(await app.find('css selector', row));
  const frameSelector = '.about-notice iframe';
  const frame = await waitUntil('the notice frame', () => app.find('css selector', frameSelector).catch(() => null));
  const sandbox = await value(`document.querySelector('${frameSelector}').getAttribute('sandbox')`);
  if (sandbox !== '') throw new Error(`the frame is not fully sandboxed: ${sandbox}`);
  const inside = await waitUntil('the notice text', async () => {
    await app.frame(frame);
    try {
      const seen = await app.run(`return {
        type: document.contentType,
        text: document.body?.textContent ?? '',
        scripts: document.querySelectorAll('script').length,
        images: document.querySelectorAll('img').length,
      }`);
      return seen.text.includes('e2e-notice-text') ? seen : null;
    } finally {
      await app.topFrame();
    }
  });
  if (inside.type !== 'text/plain') throw new Error(`the notice is ${inside.type}`);
  if (!inside.text.includes('<script>window.alert(1)</script>')) throw new Error('the markup was not shown as text');
  if (inside.scripts !== 0 || inside.images !== 0) throw new Error(`markup became elements: ${JSON.stringify(inside)}`);
  if (await app.alertOpen()) throw new Error('a script ran in the notice');
  // Back goes to the Legal page, then the first page.
  await app.click(await app.find('css selector', '.dialog-header .round-close'));
  await waitUntil('the Legal page again', async () => (await text('.about-legal a')) === 'GPL-3.0-or-later');

  // Back, then close.
  await app.click(await app.find('css selector', '.dialog-header .round-close'));
  await waitUntil('the first page', async () => (await text('.about-name')) === 'Alcedo');
  await app.click(await app.find('css selector', '.about-close .round-close'));
  await waitUntil('the dialog to close', async () => !(await isOpen()));
} finally {
  await app.close();
  rmSync(noticeFile, { force: true });
}
console.log('about: ok');
