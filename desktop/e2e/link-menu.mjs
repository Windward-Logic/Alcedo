// The right-click menu of a link in the mail. It is WebKitGTK's own menu, and
// the driver's clicks never open it, so the pointer is the headless shell's.
// The menu opens with its corner at the pointer, so its first item, which must
// be "Open Website", is just below and to the right. A link whose text names
// another address must still ask first. Run with run-e2e.sh link-menu.mjs
// (ALCEDO_MOCK=1).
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
  const openWebsiteFromMenu = async (text) => {
    const target = await pointInMail(app, `//a[normalize-space()='${text}']`);
    await pointer.moveTo(target);
    await pointer.click('right');
    await pause(1000);
    await pointer.moveTo({ x: target.x + 40, y: target.y + 18 });
    await pointer.click('left');
  };
  const dialogText = () => app.run(`return document.querySelector('[role=alertdialog]')?.textContent ?? '';`);

  await openWebsiteFromMenu('www.bank.invalid');
  const asked = await waitUntil('the link question', dialogText).catch(() => '');
  if (!asked.includes('https://tracker.newsletter.invalid/go?')) failures.push('the misleading link did not ask');
  if (asked) {
    await app.click(await app.find('xpath', "//*[@role='alertdialog']//button[normalize-space()='Cancel']"));
    await waitUntil('the question to close', async () => !(await dialogText()));
  }
  await pause(1500);
  if (opened().length !== 0) failures.push('the misleading link was opened without an answer');

  await openWebsiteFromMenu('Shop the sale');
  await waitUntil('the opener call', () => opened().length > 0).catch(() => {});
  await pause(1500);
  const links = opened();
  console.log(JSON.stringify({ asked, opened: links }, null, 2));
  if (links.length !== 1 || !links[0].startsWith('https://')) failures.push('the link did not reach the opener once');
  if ((await app.url()) !== startUrl) failures.push('the window navigated');
  if ((await app.windows()).length !== 1) failures.push('another window opened');
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: "Open Website" on a link menu opens it, and a misleading one still asks');
