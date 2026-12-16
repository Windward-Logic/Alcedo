// The extension's button on the sent toast (task B3.7). It needs a send that
// succeeds, which the seeded accounts cannot do, so this runs the test binary on
// mock data:
//   APP=<target>/debug/alcedo-desktop-test-ext \
//     ALCEDO_MOCK=1 e2e/headless.sh e2e/run-e2e.sh extension-mock.mjs
//
// 1. Write a message and send it: "Message sent" offers "Echo sent".
// 2. Pressing it shows the extension's toast.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
if (process.env.ALCEDO_MOCK !== '1') throw new Error('extension-mock.mjs needs ALCEDO_MOCK=1: it sends a message');

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  const element = (selector) => app.find('css selector', selector);
  const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`);

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);
  await app.click(await element('.rail-button[aria-label="Compose"]'));
  const to = await waitUntil('the composer', () => element('.composer input[aria-label="To"]').catch(() => null));
  await app.type(to, 'bob@example.com');
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), 'Echo sent check');
  await app.type(await element('textarea[aria-label="Message body"]'), 'See you');
  await app.click(await element('.composer-send'));

  // The send delay runs first.
  const button = `[...document.querySelectorAll('.toast')]
    .filter((t) => t.querySelector('.toast-text').textContent.startsWith('Message sent'))
    .flatMap((t) => [...t.querySelectorAll('.toast-button')])
    .find((b) => b.textContent === 'Echo sent')`;
  await waitUntil('"Echo sent" on the sent toast', () => value(`Boolean(${button})`), 60_000);
  console.log(`extension-mock: the sent toast offers "Echo sent": ${JSON.stringify(await toasts())}`);
  await app.run(`${button}.click(); return 1`);
  await waitUntil('the extension toast', async () => (await toasts()).includes('Echo sent ran'));
  console.log('extension-mock: "Echo sent" ran the extension');
} finally {
  await app.close();
}
console.log('extension-mock: ok');
