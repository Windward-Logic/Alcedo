// "Message Source" in the real app on mock data (task 7.7; the route is 7.4's).
// A message is sent to the mock with markup in its text (a script and an
// image with an error handler, each reaching for the counter on 18080, plus a
// plain remote image); its copy in Sent is the hostile source. Then:
//   1. the reader's ⋮ "Message Options" menu lists View Source and Save to File…;
//   2. View Source opens "Message Source": Close, the title, Save to File…, and
//      one frame with sandbox="" (no scripts, no popups) on the /raw/ address;
//   3. the /raw/ response is text/plain, with the CSP "default-src 'none'…", and
//      404 without the key, with a wrong key and for another message;
//   4. inside the frame the text is shown as text: the document is text/plain,
//      holds the markup as characters, and has no script or image element; no
//      script ran (no dialog) and the counter saw no request;
//   5. Save to File… writes the original bytes, only under ALCEDO_E2E_SAVE_DIR;
//   6. Close removes the frame, and the address no longer answers (404).
// The page never reads the source as HTML: the dialog holds only the frame.
// Run with ALCEDO_MOCK=1 e2e/headless.sh e2e/run-e2e.sh raw-source.mjs
import { mkdirSync, readFileSync, readdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, counterLog] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
const saveDir = process.env.ALCEDO_E2E_SAVE_DIR;
if (!configDir || !saveDir) throw new Error('run through run-e2e.sh: its folders are not set');
const COUNTER = 'http://127.0.0.1:18080';
const SUBJECT = 'Source check';
const HOSTILE =
  `<script>new Image().src='${COUNTER}/raw-script'</script>` +
  `<img src=x onerror="new Image().src='${COUNTER}/raw-onerror'">` +
  `<img src="${COUNTER}/raw-img">`;
const START = ''.repeat(12) + '';
const requests = () => readFileSync(counterLog, 'utf8').split('\n').filter(Boolean);
const saved = () => readdirSync(saveDir).filter((name) => name.endsWith('.eml'));

mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({
    reading_pane: 'bottom',
    folder_pane_accounts: 'stacked',
    window_width: 1600,
    window_height: 900,
    message_list_mode: 'flat',
    send_delay_seconds: 2,
  }),
);

const app = await openApp(application);
const failures = [];
const check = (what, ok, detail) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};
const value = (script) => app.run(`return ${script}`);
const text = (selector) => value(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`);
const click = async (selector) => app.click(await app.find('css selector', selector));
const menuItem = (label) => app.find('xpath', `//*[@role='menu']//button[@role='menuitem'][normalize-space()='${label}']`);
const openMenu = async () => {
  await click('.reader-options-button');
  await waitUntil('the menu', () => value(`Boolean(document.querySelector('.reader-options-list'))`));
};

try {
  await waitUntil('Compose', () => value(`document.querySelector('.rail-button[aria-label="Compose"]')?.disabled === false`), 30_000);
  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);

  // Send the hostile message to the mock, and open its copy in Sent.
  await click('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await app.type(await app.find('css selector', '.composer input[aria-label="To"]'), 'pat@example.com');
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), SUBJECT);
  await app.type(await app.find('css selector', 'textarea[aria-label="Message body"]'), `${START}${HOSTILE}`);
  await click('.composer-send');
  await waitUntil('the message to go', async () => (await value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`)).some((t) => t.startsWith('Message sent')), 30_000);
  await click('.account[aria-label="Alice Gmail"] .folder-button.kind-sent');
  const index = await waitUntil('the message in Sent', () =>
    value(`[...document.querySelectorAll('.row:not(.placeholder)')].find((r) => r.querySelector('.subject-line')?.textContent.includes(${JSON.stringify(SUBJECT)}))?.getAttribute('aria-rowindex') ?? null`),
  30_000);
  await click(`.row[aria-rowindex="${index}"]`);
  await waitUntil('the message in the reader', async () => (await text('.reader-subject')) === SUBJECT);

  // 1. The menu.
  await openMenu();
  const items = await value(`[...document.querySelectorAll('.reader-options-list [role=menuitem]')].map((i) => i.textContent.trim())`);
  check('the menu lists View Source and Save to File…', JSON.stringify(items) === '["View Source","Save to File…"]', items);

  // 2. View Source.
  await app.click(await menuItem('View Source'));
  await waitUntil('the source dialog', () => value(`Boolean(document.querySelector('.source-viewer .source-frame'))`), 15_000);
  const dialog = await value(`(() => {
    const d = document.querySelector('.source-viewer');
    return {
      title: d.querySelector('h2')?.textContent,
      buttons: [...d.querySelectorAll('header button')].map((b) => b.textContent.trim()),
      frames: d.querySelectorAll('iframe').length,
      sandbox: d.querySelector('iframe')?.getAttribute('sandbox'),
      src: d.querySelector('iframe')?.getAttribute('src'),
    };
  })()`);
  console.log(JSON.stringify(dialog));
  check('the dialog is GNOME’s', dialog.title === 'Message Source' && JSON.stringify(dialog.buttons) === '["Close","Save to File…"]', dialog);
  check('one frame, sandboxed with no rights', dialog.frames === 1 && dialog.sandbox === '', dialog);
  check('on the raw address with a key', /^alcedo-mail:\/\/localhost\/raw\/\d+\?k=[0-9a-f]{32}$/.test(dialog.src) || /\/raw\/\d+\?k=[0-9a-f]{32}$/.test(dialog.src), dialog.src);

  // 3. The response. The page cannot read a mail-origin response (no CORS
  // header: it should not), so the status line and headers are pinned by the
  // Rust protocol tests (5 tests, every full header string). Here: the frame the
  // dialog made, and frames made by hand on addresses that must refuse.
  const url = dialog.src;
  const bare = url.split('?')[0];
  const peek = async (selector) => {
    const frame = await app.find('css selector', selector);
    try {
      await app.frame(frame);
      return await app.run(`return {
        type: document.contentType,
        text: document.body?.textContent ?? '',
        scripts: document.querySelectorAll('script').length,
        images: document.querySelectorAll('img').length,
      }`);
    } finally {
      await app.topFrame();
    }
  };
  // 4. Inside the frame: text, not markup (poll: the frame loads after the dialog opens).
  let inside = null;
  try {
    inside = await waitUntil('the source in the frame', async () => {
      const seen = await peek('.source-viewer iframe');
      return seen.text.includes('Subject:') ? seen : null;
    }, 15_000);
  } catch (error) {
    failures.push(`the frame never showed the source: ${error.message}`);
    console.log(JSON.stringify(await peek('.source-viewer iframe').catch((e) => String(e))));
  }
  if (inside) {
    console.log(JSON.stringify({ ...inside, text: inside.text.slice(0, 120) }));
    check('the frame document is text/plain', inside.type === 'text/plain', inside.type);
    check('it shows the markup as characters', inside.text.includes('<script>new Image()') && inside.text.includes('onerror='), inside.text.slice(0, 200));
    check('no script or image element in it', inside.scripts === 0 && inside.images === 0, inside);
  }
  check('no script ran (no dialog)', !(await app.alertOpen()), 'a dialog is open');

  // Addresses that must refuse show nothing: frames made by hand, compared with the keyed one.
  const refusals = [
    ['no key', bare],
    ['an empty key', `${bare}?k=`],
    ['a wrong key', `${bare}?k=${'0'.repeat(32)}`],
    ['another message', url.replace(/\/raw\/\d+/, '/raw/999999')],
  ];
  for (const [what, address] of refusals) {
    await app.run(`document.getElementById('probe')?.remove();
      const f = document.createElement('iframe');
      f.id = 'probe'; f.src = ${JSON.stringify(address)};
      f.style.cssText = 'position:fixed;left:0;top:0;width:200px;height:100px;z-index:99';
      document.body.append(f);`);
    await pause(1200);
    const seen = await peek('#probe').catch((error) => ({ text: '', failed: error.message }));
    check(`${what} shows no source`, !seen.text.includes('Subject:') && !seen.text.includes('<script>'), seen);
  }
  await app.run(`document.getElementById('probe')?.remove()`);
  await pause(1000);
  const seen = requests();
  check('no request left for the markup', seen.length === 0, seen);

  // 5. Save to File… from the dialog: the original bytes, under the save folder only.
  const before = saved();
  await app.click(await app.find('xpath', `//*[contains(@class,'source-viewer')]//header//button[normalize-space()='Save to File…']`));
  const file = await waitUntil('the saved file', () => saved().find((name) => !before.includes(name)), 15_000);
  const bytes = readFileSync(join(saveDir, file), 'utf8');
  check('it is named as an .eml', file.endsWith('.eml'), file);
  check('it holds the original bytes', bytes.includes(`Subject: ${SUBJECT}`) && bytes.includes('<script>new Image()') && bytes.includes('\r\n'), bytes.slice(0, 160));
  if (inside) check('and the same text the frame shows', bytes.replace(/\r\n/g, '\n').startsWith(inside.text.replace(/\r\n/g, '\n').slice(0, 200)), 'differ');

  // 6. Close.
  await app.click(await app.find('xpath', `//*[contains(@class,'source-viewer')]//header//button[normalize-space()='Close']`));
  await waitUntil('the dialog to close', async () => !(await value(`Boolean(document.querySelector('.source-viewer'))`)));
  await app.run(`const f = document.createElement('iframe');
    f.id = 'probe'; f.src = ${JSON.stringify(url)};
    f.style.cssText = 'position:fixed;left:0;top:0;width:200px;height:100px;z-index:99';
    document.body.append(f);`);
  await pause(1200);
  const after = await peek('#probe').catch((error) => ({ text: '', failed: error.message }));
  check('the address stops answering once closed', !after.text.includes('Subject:'), after);
  await app.run(`document.getElementById('probe')?.remove()`);

  // The menu's own Save to File… needs no dialog.
  unlinkSync(join(saveDir, file)); // the answer is a fixed name: remove it so a second save shows
  const again = saved();
  await openMenu();
  await app.click(await menuItem('Save to File…'));
  const second = await waitUntil('the second saved file', () => saved().find((name) => !again.includes(name)), 15_000);
  check('the menu saves too, under the save folder', second.endsWith('.eml'), second);
  check('no dialog opened for it', !(await value(`Boolean(document.querySelector('.source-viewer'))`)), 'dialog open');
  check('nothing reached the network', requests().length === 0, requests());
  check('no other window', (await app.windows()).length === 1, await app.windows());
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: the source is shown as text in a sandboxed frame, runs and loads nothing, saves under the save folder only');
