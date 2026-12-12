// Sending, in the real app on mock data (task 3.8). Run with ALCEDO_MOCK=1
// ... run-e2e.sh send.mjs [OUT.png]; with a path it also saves the window
// during the first countdown (the GNOME reference `46-send-undo-toast`).
//
// With a 5 second send delay (written to the throwaway settings before the
// app starts):
// 1. Send, then Undo on the countdown: the message comes back as it was, and
//    nothing is sent.
// 2. Send again and let it go: "Message sent from …", and the message is in
//    Sent.
// 3. A failing send (a recipient at fail.example, which the mock server
//    refuses), sent with Ctrl+Enter: the reason shows and the message comes
//    back.
// 4. An HTML message, sent with Ctrl+Enter inside the editor frame, and the
//    app killed (SIGKILL) during the delay: the next start asks "Finish
//    sending this message?" (and only that), and Restore opens it in a window
//    of its own, as GNOME does.
//
// The user's own drafts folder is checked to be untouched.
import { mkdirSync, readFileSync, readdirSync, readlinkSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { openApp, waitUntil } from './webdriver.mjs';

// The demo's first account signs new mail: text is typed above the signature.
const SIGNATURE = '-- \nAlice\nSent from Alcedo';
const START = '\ue013'.repeat(12) + '\ue011';
const NEWLINE = '\ue007';

const [application, , out] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
if (!configDir.startsWith(process.env.TMPDIR ?? '/tmp')) throw new Error(`config folder is not throwaway: ${configDir}`);
const DELAY_SECONDS = 5;
const CONTROL = '';
const ENTER = '';
const RELEASE = '';

const queueFile = join(configDir, 'mock-queued-sends.json');
const realDrafts = join(homedir(), '.local', 'share', 'alcedo', 'compose-drafts');
const listing = (dir) => {
  try {
    return readdirSync(dir).map((name) => `${name}:${statSync(join(dir, name)).mtimeMs}`).sort().join(',');
  } catch {
    return 'none';
  }
};
const realBefore = listing(realDrafts);

// The mock run's layout (settings_store::mock_defaults), with the delay.
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({
    reading_pane: 'bottom',
    folder_pane_accounts: 'stacked',
    window_width: 1600,
    window_height: 900,
    send_delay_seconds: DELAY_SECONDS,
  }),
);

/** SIGKILL every process running exactly this app binary: a crash, not a quit. */
function crash() {
  const target = realpathSync(application);
  let killed = 0;
  for (const name of readdirSync('/proc')) {
    if (!/^\d+$/.test(name)) continue;
    try {
      if (realpathSync(readlinkSync(`/proc/${name}/exe`)) === target) {
        process.kill(Number(name), 'SIGKILL');
        killed += 1;
      }
    } catch {
      // The process ended, or is not ours to look at.
    }
  }
  if (killed === 0) throw new Error('no app process to kill');
}

function queued() {
  try {
    return JSON.parse(readFileSync(queueFile, 'utf8'));
  } catch {
    return [];
  }
}

function helpers(app) {
  const value = (script) => app.run(`return ${script}`);
  const element = (selector) => app.find('css selector', selector);
  // A list that redraws can take the element away between finding and clicking.
  const clickOn = async (selector) => {
    let last;
    try {
      return await waitUntil(`${selector} to take a click`, async () => {
        try {
          await app.click(await element(selector));
          return true;
        } catch (error) {
          if (!/no such element|not interactable|stale element/.test(error.message)) throw error;
          last = error;
          return false;
        }
      });
    } catch (error) {
      const shown = await app.run(`return document.body.innerText.slice(0, 600)`).catch(() => '(page unreadable)');
      throw new Error(`${error.message} (${last?.message ?? ''}); the page: ${shown}`, { cause: error });
    }
  };
  const clickButton = async (within, label) =>
    app.click(await app.find('xpath', `//*[contains(@class,'${within}')]//button[normalize-space()='${label}']`));
  const field = (label) =>
    label === 'To'
      ? element('.composer input[aria-label="To"]')
      : app.find('xpath', `//section[contains(@class,'composer')]//label[span='${label}']/input`);
  const isComposing = () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`);
  const written = () =>
    value(`(() => {
      const composer = document.querySelector('.composer:not([hidden])');
      if (!composer) return null;
      const subject = [...composer.querySelectorAll('label')]
        .find((row) => row.querySelector('span').textContent === 'Subject').querySelector('input').value;
      const to = [...composer.querySelectorAll('.recipient-chip-name')].map((chip) => chip.textContent).join(', ');
      const body = composer.querySelector('textarea')?.value ?? '(html)';
      return [to, subject, body].join('|');
    })()`);
  const toasts = () => value(`Array.from(document.querySelectorAll('.toast-text')).map((toast) => toast.textContent)`);
  const toastShows = (wanted, ms = 10_000) =>
    waitUntil(`the toast "${wanted}"`, async () => (await toasts()).includes(wanted), ms);
  const undoOn = (text) =>
    app.find('xpath', `//*[contains(@class,'toast')][span[normalize-space()='${text}']]//button[normalize-space()='Undo']`);
  const listedSubjects = () =>
    value(`Array.from(document.querySelectorAll('.row:not(.placeholder) .subject-line')).map((row) => row.textContent)`);
  const question = () => value(`document.querySelector('.dialog h2')?.textContent ?? ''`);
  const chord = (modifier, key) =>
    app.request('POST', '/actions', {
      actions: [
        {
          type: 'key',
          id: 'keyboard',
          actions: [
            { type: 'keyDown', value: modifier },
            { type: 'keyDown', value: key },
            { type: 'keyUp', value: key },
            { type: 'keyUp', value: modifier },
          ],
        },
      ],
    });
  /** Wait for the HTML editor frame to hold `text`, read inside the frame. */
  const editorShows = (text) =>
    waitUntil(`"${text}" in the editor`, async () => {
      try {
        await app.frame(await element('iframe.editor-frame'));
        return (await value(`document.getElementById('editor')?.textContent ?? ''`)).includes(text);
      } catch {
        return false;
      } finally {
        await app.topFrame();
      }
    });
  return {
    value, element, clickOn, clickButton, field, isComposing, written, toasts, toastShows, undoOn, listedSubjects, question, chord, editorShows,
  };
}

async function ready(h) {
  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => h.value(`document.querySelector('${compose}')?.disabled === false`), 30_000);
  await waitUntil('the first list', () => h.value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
}

async function write(app, h, to, subject, text) {
  await h.clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', () => h.isComposing());
  await app.type(await h.field('To'), to);
  await app.type(await h.field('Subject'), subject);
  await app.type(await h.element('textarea[aria-label="Message body"]'), `${START}${text}${NEWLINE}`);
}

const countdown = `Sending in ${DELAY_SECONDS} seconds`;

async function sendUndoSendFail() {
  const app = await openApp(application);
  try {
    const h = helpers(app);
    await ready(h);

    // 1. Send, then Undo within the delay.
    await write(app, h, 'pat@example.com', 'Lunch', 'See you at noon.');
    await h.clickOn('.composer-send');
    await h.toastShows(countdown);
    if (out) writeFileSync(out, Buffer.from(await app.screenshot(), 'base64'));
    if (await h.isComposing()) throw new Error('the message stayed on screen during the delay');
    if (queued().length !== 1) throw new Error(`the send was not kept for a crash: ${JSON.stringify(queued())}`);
    await app.click(await h.undoOn(countdown));
    await waitUntil('the message back', () => h.isComposing());
    const back = await h.written();
    if (back !== `pat@example.com|Lunch|See you at noon.\n${SIGNATURE}`) throw new Error(`the message came back as ${back}`);
    await h.toastShows('Sending canceled — message kept as a draft');
    await waitUntil('the countdown to go', async () => !(await h.toasts()).includes(countdown));
    await waitUntil('the queued copy to be forgotten', () => queued().length === 0);
    // Past the delay: nothing went.
    await new Promise((resolve) => setTimeout(resolve, (DELAY_SECONDS + 1) * 1000));
    if ((await h.toasts()).some((text) => text.startsWith('Message sent'))) throw new Error('an undone send went out');

    // 2. Send again, and let it go.
    await h.clickOn('.composer-send');
    await h.toastShows(countdown);
    await h.toastShows('Message sent from alice@gmail.com', (DELAY_SECONDS + 10) * 1000);
    if (await h.isComposing()) throw new Error('the sent message came back');
    await waitUntil('the queued copy to be forgotten', () => queued().length === 0);
    await h.clickOn('.account[aria-label="Alice Gmail"] .folder-button.kind-sent');
    await waitUntil('the message in Sent', async () => (await h.listedSubjects()).includes('Lunch'));

    // 3. A send the server refuses, with Ctrl+Enter: the reason, and the message back.
    await write(app, h, 'pat@fail.example', 'Plan', 'Tomorrow at ten.');
    await app.type(await h.element('textarea[aria-label="Message body"]'), CONTROL + ENTER + RELEASE);
    await h.toastShows(countdown);
    await h.toastShows('Send failed: smtp: the server refused the message', (DELAY_SECONDS + 10) * 1000);
    await waitUntil('the refused message back', () => h.isComposing());
    const refused = await h.written();
    if (refused !== `pat@fail.example|Plan|Tomorrow at ten.\n${SIGNATURE}`) throw new Error(`the refused message came back as ${refused}`);
    await waitUntil('the queued copy to be forgotten', () => queued().length === 0);

    // Discarded, so the next part's start has only the queued send to offer.
    await h.clickOn('.composer [aria-label="Discard Draft"]');
    await waitUntil('the discard question', async () => (await h.question()) === 'Discard draft?');
    await h.clickButton('dialog-buttons', 'Discard');
    await waitUntil('the composer to close', async () => !(await h.isComposing()));
  } finally {
    await app.close();
  }
}

async function killDuringTheDelay() {
  let app = await openApp(application);
  try {
    let h = helpers(app);
    await ready(h);
    await write(app, h, 'sam@example.com', 'Budget', 'Numbers for Q3.');
    await app.run(`const box = document.querySelector('.composer-format select');
      box.value = 'html';
      box.dispatchEvent(new Event('change', { bubbles: true }));`);
    // The page loads the body into the editor once it is ready.
    await h.editorShows('Numbers for Q3.');
    await app.run(`document.querySelector('iframe.editor-frame').scrollIntoView({ block: 'center' })`);
    await app.frame(await h.element('iframe.editor-frame'));
    await app.click(await h.element('#editor'));
    const focused = await h.value(`document.activeElement?.id ?? ''`);
    await h.chord(CONTROL, ENTER);
    await app.topFrame();
    try {
      await h.toastShows(countdown);
    } catch (error) {
      const shown = await h.value(`document.body.innerText.slice(0, 400)`);
      throw new Error(`${error.message}; focus in the frame was on "${focused}"; the page: ${shown}`, { cause: error });
    }
    await waitUntil('the send kept for a crash', () => queued().length === 1, 2_000);
    crash();
    await app.close();

    app = await openApp(application);
    h = helpers(app);
    await waitUntil('the question about the unfinished send', async () => (await h.question()) === 'Finish sending this message?', 30_000);
    const main = await app.request('GET', '/window');
    await h.clickButton('dialog-buttons', 'Restore');
    const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main));
    if (await h.isComposing()) throw new Error('the restored message took the main window too');
    await app.request('POST', '/window', { handle: own });
    await waitUntil('the message to check and send again', () => h.isComposing());
    const restored = await h.written();
    if (restored !== 'sam@example.com|Budget|(html)') throw new Error(`restored as ${restored}`);
    await h.editorShows('Numbers for Q3.');
    // One question for one message: no "Restore unsent message?" after it.
    await new Promise((resolve) => setTimeout(resolve, 1000));
    if ((await h.question()) !== '') throw new Error(`a second question: ${await h.question()}`);
    await app.request('POST', '/window', { handle: main });
    if ((await h.question()) !== '') throw new Error(`a second question: ${await h.question()}`);
    if ((await h.toasts()).some((text) => text.startsWith('Message sent'))) throw new Error('the restored message was sent by itself');
    await waitUntil('the queued copy to be forgotten', () => queued().length === 0);
  } finally {
    await app.close();
  }
}

await sendUndoSendFail();
await killDuringTheDelay();

const realAfter = listing(realDrafts);
if (realAfter !== realBefore) throw new Error(`the user's own drafts folder changed: ${realBefore} -> ${realAfter}`);
console.log('send: ok');
