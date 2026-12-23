// "Search the web" on the right-click menu of text selected in the mail. It is
// WebKitGTK's own menu, so the pointer is the headless shell's (pointer.mjs).
// The menu opens with its corner at the pointer: "Copy" is its first item and
// "Search the web" must be the second. The text goes to the opener as a search
// address, and only text that is selected is offered. Run with
// run-e2e.sh search-menu.mjs (ALCEDO_MOCK=1).
import { readFileSync } from 'node:fs';

import { pointInMail, takePointer } from './pointer.mjs';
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
  await app.request('POST', '/window/maximize', {});
  await pause(1500);
  const startUrl = await app.url();
  const pointer = await takePointer(app);
  // The paragraph is as wide as the mail; its text starts at the left.
  const middle = await pointInMail(app, "//p[starts-with(normalize-space(), 'Take 40% off')]");
  const frameLeft = await app.run(`return document.querySelector('iframe.mail-frame').getBoundingClientRect().x`);
  const onText = { x: frameLeft + 60, y: middle.y };
  const chooseSecondItem = async () => {
    await pointer.click('right');
    await pause(1000);
    if (process.env.E2E_MENU_HOOK) await (await import(process.env.E2E_MENU_HOOK)).default();
    await pointer.moveTo({ x: onText.x + 40, y: onText.y + 46 });
    await pointer.click('left');
    await pause(1000);
    await pointer.moveTo(onText);
  };

  await pointer.moveTo(onText);
  await chooseSecondItem();
  if (opened().length !== 0) failures.push('a search was offered with nothing selected');
  // Out of whatever that menu left open.
  await pointer.click('left');
  await pause(1000);

  await pointer.click('left', 3);
  await pause(500);
  await chooseSecondItem();
  await waitUntil('the opener call', () => opened().length > 0).catch(() => {});
  await pause(1000);
  const links = opened();
  console.log(JSON.stringify({ opened: links }, null, 2));
  const searched = links.length === 1 ? new URL(links[0]).searchParams.get('q') : null;
  if (searched !== 'Take 40% off everything this week.') failures.push('the selected text was not searched for once');
  if ((await app.url()) !== startUrl) failures.push('the window navigated');
  if ((await app.windows()).length !== 1) failures.push('another window opened');
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: "Search the web" looks up the selected text in the browser');
