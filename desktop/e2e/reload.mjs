// Page reload: open the second mail, reload the page, and check the same
// mail comes back with its body and the list rows (the front end starts over
// from a new snapshot). Run with run-e2e.sh reload.mjs.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ARROW_DOWN = '';

const app = await openApp(application);
const screenState = () =>
  app.run(`const frame = document.querySelector('iframe.mail-frame');
           const rows = document.querySelectorAll('.row:not(.placeholder)').length;
           const subject = document.querySelector('.reader-subject')?.textContent ?? null;
           const selected = document.querySelector('.row[aria-selected="true"]')?.getAttribute('aria-rowindex') ?? null;
           return frame && rows > 0 ? { subject, selected, rows, src: frame.src } : null;`);
let failed;
try {
  const first = await waitUntil('the first mail', screenState, 30_000);
  await app.run("document.querySelector('.list-scroll').focus()");
  await app.type(await app.find('css selector', '.list-scroll'), ARROW_DOWN);
  // The reader can change before the list marks the new row, so wait for both.
  const before = await waitUntil('the second mail', async () => {
    const state = await screenState();
    return state && state.src !== first.src && state.selected === '2' ? state : null;
  });
  await app.request('POST', '/refresh', {});
  const after = await waitUntil('the screen after reload', screenState, 30_000);
  console.log(JSON.stringify({ before, after }, null, 2));
  failed = after.subject !== before.subject || after.selected !== before.selected || after.src !== before.src;
} finally {
  await app.close();
}
console.log(failed ? 'FAILED: reload did not restore the same screen' : 'PASSED: reload restored the same mail, body and rows');
process.exit(failed ? 1 : 0);
