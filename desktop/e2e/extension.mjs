// The extension seam in the real app, with the public test extension (task B1.6).
// Run only through seeded.sh, against the test binary, so the REAL engine runs on
// the seeded demo database (every server refused at once):
//   APP=<target>/debug/alcedo-desktop-test-ext \
//     e2e/seeded.sh e2e/headless.sh e2e/run-e2e.sh extension.mjs
//
// 1. The seeded accounts are shown offline: the banner names all three.
// 2. Preferences has an "Echo" page; its Ping button goes page -> Rust rules ->
//    engine extension -> event -> rules -> page, and "Pong 1" appears (then "Pong 2").
// 3. The sidebar's "Echo" row opens a list of the seeded Inbox's first three messages
//    (filled by the engine extension).
// 4. The row menu of a message offers "Echo", and running it shows the extension's toast.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
if (process.env.ALCEDO_MOCK) throw new Error('extension.mjs needs the real engine: run it through seeded.sh');

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  const element = (selector) => app.find('css selector', selector);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const rows = () => value(`document.querySelectorAll('.message-list .row:not(.placeholder)').length`);

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);

  // 1. Offline banners: the demo accounts' servers refuse at once.
  const banner = await waitUntil('the offline banner', async () => (await text('.auth-banner-title')) || null, 30_000);
  for (const name of ['Alice Gmail', 'Bob Outlook', 'Carol Yahoo']) {
    if (!banner.includes(name)) throw new Error(`the banner does not name ${name}: ${banner}`);
  }
  if (!banner.includes('offline')) throw new Error(`the banner does not say offline: ${banner}`);

  // 2. The Echo Preferences page and a round trip through the real engine.
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
  await waitUntil('the Preferences window', () => value(`Boolean(document.querySelector('.prefs-dialog'))`));
  const tab = `//*[contains(@class,"prefs-tabs")]//button[.//span[.="Echo"]]`;
  await waitUntil('the Echo tab to be uncovered', () =>
    value(`(() => {
      const target = document.evaluate('${tab}', document, null, 9, null).singleNodeValue;
      if (!target) return false;
      const box = target.getBoundingClientRect();
      const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return top === target || target.contains(top);
    })()`),
  );
  await app.click(await byXpath('the Echo tab', tab));
  await waitUntil('the Echo page', () => value(`Boolean(document.querySelector('.extension-page[data-extension="echo"] .echo-ping'))`));
  for (const n of [1, 2]) {
    await app.click(await element('.echo-ping'));
    await waitUntil(`"Pong ${n}"`, async () => (await text('.echo-answer')) === `Pong ${n}`);
  }
  await app.click(await element('.prefs-dialog .round-close'));
  await waitUntil('Preferences to close', async () => !(await value(`Boolean(document.querySelector('.prefs-dialog'))`)));

  // 3. The Echo row: the Inbox's first three messages.
  await app.click(await byXpath('the Echo row', `//button[contains(@class,"extension-row")][.//span[.="Echo"]]`));
  await waitUntil('three messages in the Echo list', async () => (await rows()) === 3);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  if ((await rows()) !== 3) throw new Error(`the Echo list holds ${await rows()} messages`);

  // 4. The row menu offers "Echo". The offline toasts lie over the window's foot, where
  // the menu's last item is: close them first.
  await waitUntil('the toasts to be closed', async () => {
    await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
    return (await value(`document.querySelectorAll('.toast').length`)) === 0;
  });
  await app.run(`
    const target = document.querySelector('.message-list .row:not(.placeholder)');
    const { x, y } = target.getBoundingClientRect();
    target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x + 40, clientY: y + 10 }));
    return 1;`);
  await waitUntil('Echo in the row menu', () =>
    value(`[...document.querySelectorAll('.menu button[role="menuitem"]')].some((b) => b.textContent.trim() === 'Echo')`),
  );
  await app.click(await byXpath('Echo in the row menu', `//button[@role="menuitem"][.="Echo" or .//*[.="Echo"]]`));
  await waitUntil('the Echo toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent.startsWith('Echo: '))`),
  );
} finally {
  await app.close();
}
console.log('extension: ok');
