// Phase 7.5: the composer's Sign and Encrypt switches and its Help, in the real
// app on the extras demo (ALCEDO_MOCK=extras e2e/headless.sh e2e/run-e2e.sh
// pgp-compose.mjs). Alice has a key and knows Jordan's; Bob has no key.
//
// Wide window (1600 px), five-second send delay so the queued send can be read
// from the mock's own queue file (the mock records what it is handed):
//  1. The switches show for Alice and are gone for Bob.
//  2. To Jordan: Encrypt is on offer with no note; Sign and Encrypt on, Send:
//     the queued message says sign and encrypt. Undo brings it back.
//  3. An address typed (not yet a chip) with no key: Send is refused with
//     "Missing public keys for: ..." and nothing is queued; the note names the
//     address; Encrypt stays as chosen but can be turned off, and then not on.
//  4. Sent with Encrypt off, the message goes signed and not encrypted: what
//     the screen shows is what is sent.
//  5. The "?" opens Help at the Compose topic.
// Narrow window (900 px, a second start):
//  6. The header folds into "Compose Options" (Cc, Bcc, Open in New Window,
//     Help); Cc shows its field; Help opens at Compose.
//
// WebKitWebDriver types capitals as small letters.
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
if (!configDir.startsWith(process.env.TMPDIR ?? '/tmp')) throw new Error(`config folder is not throwaway: ${configDir}`);
const DELAY_SECONDS = 5;
const ENTER = '';
const HELP_PAGE = 'alcedo-mail://localhost/help/';
const realDrafts = join(homedir(), '.local', 'share', 'alcedo', 'compose-drafts');
const listing = () => {
  try {
    return readdirSync(realDrafts).join(',');
  } catch {
    return 'none';
  }
};
const realBefore = listing();
const queueFile = join(configDir, 'mock-queued-sends.json');
const failures = [];
const check = (what, ok, detail) => {
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};

const settings = (width) => {
  mkdirSync(configDir, { recursive: true });
  writeFileSync(
    join(configDir, 'settings-mock.json'),
    JSON.stringify({
      reading_pane: 'bottom',
      folder_pane_accounts: 'stacked',
      window_width: width,
      window_height: 900,
      send_delay_seconds: DELAY_SECONDS,
    }),
  );
};
const queued = () => {
  try {
    return JSON.parse(readFileSync(queueFile, 'utf8'));
  } catch {
    return [];
  }
};

async function session(width, steps) {
  settings(width);
  const app = await openApp(application);
  try {
    const value = (expression) => app.run(`return ${expression}`);
    const element = (selector) => app.find('css selector', selector);
    const clickOn = (selector) => {
      let last = '';
      return waitUntil(`${selector} to take a click (${last})`, async () => {
        try {
          await app.click(await element(selector));
          return true;
        } catch (error) {
          last = error.message;
          if (!/no such element|not interactable|stale element|disabled|intercepted/.test(error.message)) throw error;
          return false;
        }
      }).catch(async (error) => {
        const covering = await value(`(() => { const r = document.querySelector('${selector}').getBoundingClientRect(); const e = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return e ? e.outerHTML.slice(0, 200) : null; })()`).catch(() => '?');
        throw new Error(`${error.message}; last: ${last}; covering: ${covering}`);
      });
    };
    const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`);
    const toWindow = (handle) => app.request('POST', '/window', { handle });
    const h = { value, element, clickOn, toasts, toWindow };
    await waitUntil('Compose to come on', () => value(`document.querySelector('.rail-button[aria-label="Compose"], .list-compose')?.disabled === false`), 30_000).catch(() => {});
    await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
    await steps(app, h);
  } finally {
    await app.close();
  }
}

/** The help window of this session opens at `topic`. */
async function helpOpensAt(app, h, topic, main, open) {
  await open();
  const handle = await waitUntil('a help window', async () => (await app.windows()).find((one) => one !== main), 15_000);
  const url = await waitUntil('the help page', async () => {
    await h.toWindow(handle);
    try {
      const now = await app.url();
      return now.startsWith(HELP_PAGE) ? now : null;
    } finally {
      await h.toWindow(main);
    }
  });
  check(`help opened at ${topic}`, url.endsWith(`#${topic}`), url);
}

await session(1600, async (app, h) => {
  const { value, element, clickOn, toasts } = h;
  const main = await app.request('GET', '/window');
  const pgpRow = '.composer .composer-pgp';
  const toggle = (label) => `${pgpRow} button[aria-label="${label}"]`;
  const pressed = (label) => value(`document.querySelector('${toggle(label)}')?.getAttribute('aria-pressed') === 'true'`);
  const disabled = (label) => value(`document.querySelector('${toggle(label)}')?.disabled ?? null`);
  const note = () => value(`document.querySelector('${pgpRow} .composer-pgp-note')?.textContent ?? ''`);
  const hasRow = () => value(`Boolean(document.querySelector('${pgpRow}'))`);
  const chooseAccount = (account) =>
    app.run(`const select = document.querySelector('.composer .composer-account select');
      const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set;
      set.call(select, '${account}');
      select.dispatchEvent(new Event('change', { bubbles: true }));`);
  const to = () => element('.composer input[aria-label="To"]');
  const chips = () => value(`[...document.querySelectorAll('.composer .recipient-chip-name')].map((c) => c.textContent)`);

  await clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));

  // 1. Alice has switches; Bob has none.
  await waitUntil("Alice's switches", hasRow);
  check('Sign starts off (Sign outgoing mail is off)', !(await pressed('Sign this message')), 'on');
  const accounts = await value(`[...document.querySelectorAll('.composer .composer-account select option')].map((o) => o.value)`);
  await chooseAccount(accounts[1]);
  await waitUntil('the switches to go for Bob', async () => !(await hasRow()));
  await chooseAccount(accounts[0]);
  await waitUntil('the switches to come back for Alice', hasRow);

  // 2. Jordan has a key: Encrypt is on offer. Both on, Send.
  await app.type(await to(), `jordan@example.com${ENTER}`);
  await waitUntil("Jordan's chip", async () => (await chips()).length === 1);
  check('no note while every recipient has a key', (await note()) === '', await note());
  check('Encrypt is on offer', (await disabled('Encrypt this message')) === false, await disabled('Encrypt this message'));
  await clickOn(toggle('Sign this message'));
  await clickOn(toggle('Encrypt this message'));
  await waitUntil('Sign and Encrypt to show on', async () => (await pressed('Sign this message')) && (await pressed('Encrypt this message')));
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), 'Signed and sealed');
  await app.type(await element('textarea[aria-label="Message body"]'), 'Hello Jordan.');
  await clickOn('.composer-send');
  await waitUntil('the send to be queued', () => queued().length === 1, 10_000);
  const first = queued()[0].draft;
  console.log(JSON.stringify({ queued: { sign: first.sign, encrypt: first.encrypt } }));
  check('the queued message is signed and encrypted', first.sign === true && first.encrypt === true, first);
  const countdown = `Sending in ${DELAY_SECONDS} seconds`;
  await waitUntil('the countdown', async () => (await toasts()).includes(countdown));
  await app.click(await waitUntil('Undo', () => app.find('xpath', `//*[contains(@class,'toast')][span[normalize-space()='${countdown}']]//button[normalize-space()='Undo']`).catch(() => null)));
  await waitUntil('the message back', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await waitUntil('the queue to be empty', () => queued().length === 0);
  await waitUntil('the switches as they were', async () => (await pressed('Sign this message')) && (await pressed('Encrypt this message')));

  // 3. A typed address with no key: refused, nothing queued, then the note.
  await app.type(await to(), 'stranger@example.org');
  await clickOn('.composer-send');
  const refusal = 'Missing public keys for: stranger@example.org';
  await waitUntil('the refusal', async () => (await toasts()).includes(refusal), 10_000).catch(async (error) => {
    throw new Error(`${error.message}; toasts ${JSON.stringify(await toasts())}, queued ${queued().length}, queued ${JSON.stringify(queued().map((q) => [q.draft.to, q.draft.sign, q.draft.encrypt]))}`);
  });
  await pause(500);
  check('a refused send queued nothing', queued().length === 0, queued().length);
  await waitUntil('the note beside the switches', async () => (await note()) === refusal);
  check('Encrypt stays as chosen (on)', await pressed('Encrypt this message'), 'off');
  check('Encrypt can be turned off', (await disabled('Encrypt this message')) === false, await disabled('Encrypt this message'));
  check('Sign stays on', await pressed('Sign this message'), 'off');
  await clickOn(toggle('Encrypt this message'));
  await waitUntil('Encrypt off', async () => !(await pressed('Encrypt this message')));
  check('Encrypt cannot be turned on again', (await disabled('Encrypt this message')) === true, await disabled('Encrypt this message'));

  // 4. What the screen shows is what goes: signed, not encrypted.
  await clickOn('.composer-send');
  await waitUntil('the send to be queued again', () => queued().length === 1, 10_000);
  const second = queued()[0].draft;
  console.log(JSON.stringify({ queuedAfter: { sign: second.sign, encrypt: second.encrypt, to: second.to } }));
  check('the second message is signed and not encrypted', second.sign === true && second.encrypt === false, second);
  await app.click(await waitUntil('Undo', () => app.find('xpath', `//*[contains(@class,'toast')][span[normalize-space()='${countdown}']]//button[normalize-space()='Undo']`).catch(() => null)));
  await waitUntil('the message back again', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));

  // 5. "?" opens Help at Compose.
  await helpOpensAt(app, h, 'compose', main, () => clickOn('.composer .composer-help'));
  check('one help window', (await app.windows()).length === 2, (await app.windows()).length);
});

// 6. Narrow: the header folds into "Compose Options".
await session(900, async (app, h) => {
  const { value, clickOn } = h;
  // The first start left a message open, so this one offers it back: not wanted.
  const asked = await waitUntil('the question about the last session', async () => ((await value(`document.querySelector('.dialog h2')?.textContent ?? ''`)) === 'Restore unsent message?' ? true : null), 10_000).catch(() => false);
  if (asked) {
    await app.click(await app.find('xpath', `//*[contains(@class,'dialog-buttons')]//button[normalize-space()='Discard']`));
    await waitUntil('the question to close', async () => (await value(`document.querySelector('.dialog h2')?.textContent ?? ''`)) === '');
  }
  const main = await app.request('GET', '/window');
  const compose = '.rail-button[aria-label="Compose"]';
  await clickOn(compose);
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  const menu = '.composer button[aria-label="Compose Options"]';
  await waitUntil('Compose Options', () => value(`Boolean(document.querySelector('${menu}'))`));
  check('the Help button folded away', (await value(`Boolean(document.querySelector('.composer .composer-help'))`)) === false, 'still there');
  check('the title folded away', (await value(`Boolean(document.querySelector('.composer .composer-title'))`)) === false, 'still there');
  await clickOn(menu);
  const items = await value(`[...document.querySelectorAll('.composer [role^=menuitem]')].map((i) => i.textContent)`);
  console.log(JSON.stringify({ menu: items }));
  check('the menu items', items.join('|') === 'Cc|Bcc|Open in New Window|Help', items);
  await app.click(await app.find('xpath', `//*[contains(@class,'composer')]//*[@role='menuitemcheckbox'][normalize-space()='Cc']`));
  await waitUntil('the Cc field', () => value(`Boolean(document.querySelector('.composer input[aria-label="Cc"]'))`));
  await helpOpensAt(app, h, 'compose', main, async () => {
    await clickOn(menu);
    await app.click(await app.find('xpath', `//*[contains(@class,'composer')]//*[@role='menuitem'][normalize-space()='Help']`));
  });
});

check('the real drafts folder was not touched', listing() === realBefore, listing());
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: switches for Alice only; Encrypt needs a key per recipient; queued sign/encrypt as shown; a keyless typed address stops an encrypted send; "?" and Compose Options open Help at Compose');
