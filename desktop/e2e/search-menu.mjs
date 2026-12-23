// "Search the web" on the right-click menu of text selected in the mail. It is
// WebKitGTK's own menu, so the pointer is the headless shell's (pointer.mjs).
// The menu opens with its corner at the pointer: "Copy" is its first item and
// "Search the web" must be the second. The default browser (a stub Firefox) is
// asked to search; with no browser that can be asked, the opener gets a search
// address. Only text that is selected is offered. Run with
// run-e2e.sh search-menu.mjs (ALCEDO_MOCK=1).
import { readFileSync, writeFileSync } from 'node:fs';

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

  const searchForText = async (count) => {
    await pointer.click('left', 3);
    await pause(500);
    await chooseSecondItem();
    await waitUntil('the browser', () => opened().length >= count).catch(() => {});
    await pause(1000);
  };
  await searchForText(1);
  // Another default browser, one that takes only addresses.
  const applications = `${process.env.XDG_DATA_HOME}/applications`;
  writeFileSync(
    `${applications}/plain.desktop`,
    '[Desktop Entry]\nType=Application\nName=Plain\nExec=true %u\nMimeType=x-scheme-handler/https;\n',
  );
  writeFileSync(
    `${process.env.XDG_CONFIG_HOME}/mimeapps.list`,
    '[Default Applications]\nx-scheme-handler/https=plain.desktop\n',
  );
  await pause(1500);
  await searchForText(2);
  const calls = opened();
  console.log(JSON.stringify({ opened: calls }, null, 2));
  const text = 'Take 40% off everything this week.';
  if (calls.length !== 2) failures.push(`${calls.length} searches instead of 2`);
  if (calls[0] !== `firefox --search ${text}`) failures.push('the browser was not asked to search');
  if (!URL.canParse(calls[1] ?? '') || new URL(calls[1]).searchParams.get('q') !== text) {
    failures.push('the opener did not get a search address');
  }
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
