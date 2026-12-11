// Link clicks: clicks the "Shop the sale" link inside the newsletter's
// sandboxed frame (a WebDriver element click from inside the frame; page
// coordinates are unreliable because the window resizes after it opens) and
// checks the link went to the system opener (a stub, see run-e2e.sh) while
// the window stayed put. Run with run-e2e.sh links.mjs (ALCEDO_MOCK=1).
import { readFileSync } from 'node:fs';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const opened = () => readFileSync(process.env.E2E_OPENED_LOG, 'utf8').split('\n').filter(Boolean);

const app = await openApp(application);
const failures = [];
try {
  await waitUntil(
    'the newsletter',
    () =>
      app.run(`const s = document.querySelector('.reader-subject')?.textContent ?? '';
               return Boolean(document.querySelector('iframe.mail-frame')) && s.startsWith('Spring sale');`),
    30_000,
  );
  await pause(1500);
  const startUrl = await app.url();
  // In a window this small the mail starts below the reader's edge, and the
  // driver scrolls only inside the frame; scroll the reader as a user would.
  await app.run(`document.querySelector('iframe.mail-frame').scrollIntoView({ block: 'end' })`);
  const frame = await app.find('css selector', 'iframe.mail-frame');
  await app.request('POST', '/frame', { id: { 'element-6066-11e4-a52e-4f735466cecf': frame } });
  const link = await app.find('xpath', "//a[normalize-space()='Shop the sale']");
  await app.click(link);
  await app.request('POST', '/frame', { id: null });
  const links = await waitUntil('the opener call', () => (opened().length > 0 ? opened() : null)).catch(() => []);
  const url = await app.url();
  const windows = (await app.windows()).length;
  console.log(JSON.stringify({ opened: links, url, windows }, null, 2));
  if (links.length !== 1 || !links[0].startsWith('https://')) failures.push('the link did not reach the opener once');
  if (url !== startUrl) failures.push(`window navigated to ${url}`);
  if (windows !== 1) failures.push(`${windows} windows open`);
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: the link went to the system opener; the window stayed put');
