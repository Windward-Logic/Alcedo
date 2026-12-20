// Link clicks inside the newsletter's sandboxed frame (WebDriver element
// clicks from inside the frame; page coordinates are unreliable because the
// window resizes after it opens). A link whose text names another address
// must ask first, and Cancel must open nothing; an ordinary one must go
// straight to the system opener (a stub, see run-e2e.sh) while the window
// stays put. Run with run-e2e.sh links.mjs (ALCEDO_MOCK=1).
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
  const clickInMail = async (text) => {
    // In a window this small the mail starts below the reader's edge, and the
    // driver scrolls only inside the frame; scroll the reader as a user would.
    await app.run(`document.querySelector('iframe.mail-frame').scrollIntoView({ block: 'end' })`);
    const frame = await app.find('css selector', 'iframe.mail-frame');
    await app.request('POST', '/frame', { id: { 'element-6066-11e4-a52e-4f735466cecf': frame } });
    const link = await app.find('xpath', `//a[normalize-space()='${text}']`);
    // Read through the driver: the frame itself runs no script.
    const attribute = (name) => app.request('GET', `/element/${link}/attribute/${name}`);
    const [title, href] = [await attribute('title'), await attribute('href')];
    if (!title || title !== href) failures.push(`"${text}" shows ${JSON.stringify(title)}, but goes to ${JSON.stringify(href)}`);
    await app.click(link);
    await app.request('POST', '/frame', { id: null });
  };
  const dialogText = () => app.run(`return document.querySelector('[role=alertdialog]')?.textContent ?? '';`);

  await clickInMail('www.bank.invalid');
  const asked = await waitUntil('the link question', dialogText).catch(() => '');
  console.log(JSON.stringify({ asked, openedBeforeAnswer: opened() }));
  if (!asked.includes('www.bank.invalid') || !asked.includes('https://tracker.newsletter.invalid/go?')) {
    failures.push('the misleading link did not show the real address');
  }
  if (opened().length !== 0) failures.push('the misleading link was opened before the answer');
  if (asked) {
    await app.click(await app.find('xpath', "//*[@role='alertdialog']//button[normalize-space()='Cancel']"));
    await waitUntil('the question to close', async () => !(await dialogText()));
    // The opener runs apart from the window, so give it time to show up.
    await pause(1500);
    if (opened().length !== 0) failures.push('Cancel still opened the link');
  }

  // Review finding 10: a host with an umlaut and escapes in odd forms still asks.
  await clickInMail('www.orders.invalid');
  const askedIdn = await waitUntil('the question for the odd link', dialogText).catch(() => '');
  if (!askedIdn.includes('www.orders.invalid') || !askedIdn.includes('newsletter.invalid')) {
    failures.push(`the odd link did not ask with its real address: ${JSON.stringify(askedIdn)}`);
  }
  if (askedIdn) {
    await app.click(await app.find('xpath', "//*[@role='alertdialog']//button[normalize-space()='Cancel']"));
    await waitUntil('the question to close', async () => !(await dialogText()));
    await pause(1500);
    if (opened().length !== 0) failures.push('Cancel still opened the odd link');
  }

  await clickInMail('Shop the sale');
  const links = await waitUntil('the opener call', () => (opened().length > 0 ? opened() : null)).catch(() => []);
  const url = await app.url();
  const windows = (await app.windows()).length;
  console.log(JSON.stringify({ opened: links, url, windows }, null, 2));
  if (links.length !== 1 || !links[0].startsWith('https://')) failures.push('the link did not reach the opener once');
  if (await dialogText()) failures.push('an ordinary link asked a question');
  if (url !== startUrl) failures.push(`window navigated to ${url}`);
  if (windows !== 1) failures.push(`${windows} windows open`);
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: a misleading link asked and Cancel opened nothing; an ordinary one went to the system opener');
