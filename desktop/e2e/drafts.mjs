// Saving the message being written, in the real app on mock data (task 3.7).
//
// ALCEDO_MOCK=1: the message goes to the Drafts folder after a pause and its
// row shows there; picking that row brings the message back; Discard deletes
// the copy.
//
// ALCEDO_MOCK=draft-error (every save to Drafts is refused): the refusal shows,
// the file on this computer is kept, and when the app is killed (SIGKILL, as a
// crash) the next start offers the message back with its fields, body and the
// bytes of its attachment. Escape on that question removes nothing.
//
// The folder for local drafts is under the throwaway config folder that
// run-e2e.sh sets (ALCEDO_DESKTOP_CONFIG_DIR); the check also proves the
// user's own drafts folder was not touched.
// Run with ALCEDO_MOCK=1 (or draft-error) ... run-e2e.sh drafts.mjs.
import { mkdirSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { openApp, waitUntil } from './webdriver.mjs';

// The demo's first account signs new mail: text is typed above the signature.
const SIGNATURE = '-- \nAlice\nSent from Alcedo';
const START = '\ue013'.repeat(12) + '\ue011';
const NEWLINE = '\ue007';

const [application] = process.argv.slice(2);
const pickDir = process.env.ALCEDO_E2E_PICK_DIR;
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!pickDir || !configDir) throw new Error('ALCEDO_E2E_PICK_DIR and ALCEDO_DESKTOP_CONFIG_DIR are not set (run-e2e.sh sets them)');
const mode = process.env.ALCEDO_MOCK;
const ESCAPE = '';
const PDF = Buffer.concat([Buffer.from('%PDF-1.4 '), Buffer.alloc(3000, 0x41)]);

const localDrafts = join(configDir, 'compose-drafts');
const realDrafts = join(homedir(), '.local', 'share', 'alcedo', 'compose-drafts');
const listing = (dir) => {
  try {
    return readdirSync(dir).map((name) => `${name}:${statSync(join(dir, name)).mtimeMs}`).sort().join(',');
  } catch {
    return 'none';
  }
};
const realBefore = listing(realDrafts);
// This run's drafts must never be the user's: the folder is under a temp dir.
if (!localDrafts.startsWith(process.env.TMPDIR ?? '/tmp')) throw new Error(`drafts folder is not throwaway: ${localDrafts}`);

function offer(files) {
  mkdirSync(pickDir, { recursive: true });
  for (const name of readdirSync(pickDir)) rmSync(join(pickDir, name));
  for (const [name, content] of Object.entries(files)) writeFileSync(join(pickDir, name), content);
}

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
      // A timeout says nothing about why: add what the page shows.
      const shown = await app.run(`return document.body.innerText.slice(0, 600)`).catch(() => '(page unreadable)');
      throw new Error(`${error.message} (${last?.message ?? ''}); the page: ${shown}`, { cause: error });
    }
  };
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) => waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const field = (label) =>
    label === 'To'
      ? app.find('css selector', '.composer input[aria-label="To"]')
      : app.find('xpath', `//section[contains(@class,'composer')]//label[span='${label}']/input`);
  const chips = () => value(`Array.from(document.querySelectorAll('.composer-attachment')).map((chip) => chip.textContent)`);
  const written = () =>
    value(`(() => {
      const composer = document.querySelector('.composer');
      const subject = [...composer.querySelectorAll('label')]
        .find((row) => row.querySelector('span').textContent === 'Subject').querySelector('input').value;
      const to = [...composer.querySelectorAll('.recipient-chip-name')].map((chip) => chip.textContent).join(', ');
      return [to, subject, composer.querySelector('textarea').value].join('|');
    })()`);
  const status = () => text('.composer-status');
  const statusIs = (wanted, ms = 20_000) => waitUntil(`the title to say "${wanted}"`, async () => (await status()) === wanted, ms);
  const toastText = () => value(`Array.from(document.querySelectorAll('.toast-text')).map((toast) => toast.textContent).join('|')`);
  const draftsFolder = '.account[aria-label="Alice Gmail"] .folder-button.kind-drafts';
  const listedSubjects = () =>
    value(`Array.from(document.querySelectorAll('.row:not(.placeholder) .subject-line')).map((row) => row.textContent)`);
  return { value, element, clickOn, text, textIs, field, chips, written, status, statusIs, toastText, draftsFolder, listedSubjects };
}

async function startComposing(app, h) {
  const compose = '.rail-button[aria-label="Compose"]';
  await waitUntil('Compose to come on', () => h.value(`document.querySelector('${compose}')?.disabled === false`), 30_000);
  await waitUntil('the first list', () => h.value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  await h.clickOn(compose);
  await waitUntil('the composer', () => h.value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await app.type(await h.field('To'), 'pat@example.com');
  await app.type(await h.field('Subject'), 'Lunch');
  await app.type(await h.element('textarea[aria-label="Message body"]'), `${START}See you at noon.${NEWLINE}`);
  offer({ 'report.pdf': PDF });
  await h.clickOn('.composer-tools button[aria-label="Attach files"]');
  await waitUntil('the attachment chip', async () => (await h.chips()).length === 1);
}

async function saveToDrafts() {
  const app = await openApp(application);
  try {
    const h = helpers(app);
    await startComposing(app, h);
    // The file first, then the Drafts folder: the title follows both.
    await h.statusIs('Draft saved on this computer');
    await h.statusIs('Draft saved to Drafts');

    // The row is in Drafts; the first row of a list that is drawn opens nothing.
    await h.clickOn(h.draftsFolder);
    await waitUntil('the draft in Drafts', async () => (await h.listedSubjects()).includes('Lunch'));
    if ((await h.written()) !== `pat@example.com|Lunch|See you at noon.\n${SIGNATURE}`) throw new Error('the message changed');

    // A mail covers the composer; the draft's row brings the message back.
    await h.clickOn('.everything');
    await waitUntil('a mail row', () => h.value(`Boolean(document.querySelector('.row:not(.placeholder)'))`));
    await h.clickOn('.row:not(.placeholder)');
    await waitUntil('the composer to hide', async () => !(await h.value(`Boolean(document.querySelector('.composer:not([hidden])'))`)));
    await h.clickOn(h.draftsFolder);
    await waitUntil('the draft in Drafts', async () => (await h.listedSubjects()).includes('Lunch'));
    await h.clickOn('.row:not(.placeholder)');
    await waitUntil('the composer again', () => h.value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
    if ((await h.written()) !== `pat@example.com|Lunch|See you at noon.\n${SIGNATURE}`) throw new Error(`the draft opened as ${await h.written()}`);
    if ((await h.chips()).length !== 1) throw new Error('the attachment did not come back');

    // Discard deletes the copy in Drafts.
    await h.clickOn('.composer [aria-label="Discard Draft"]');
    await h.textIs('.dialog h2', 'Discard draft?');
    await app.click(await app.find('xpath', "//*[contains(@class,'dialog-buttons')]//button[normalize-space()='Discard']"));
    await waitUntil('the draft to leave Drafts', async () => !(await h.listedSubjects()).includes('Lunch'));
    await waitUntil('no draft file left', () => readdirSync(localDrafts).filter((n) => n.endsWith('.json')).length === 0);
  } finally {
    await app.close();
  }
}

async function crashAndRecover() {
  let app = await openApp(application);
  let h = helpers(app);
  try {
    await startComposing(app, h);
    await h.statusIs('Draft saved on this computer');
    // The refusal shows, and the file stays.
    await h.statusIs("Couldn't save to Drafts — kept on this computer");
    await waitUntil("the toast about Drafts", async () => (await h.toastText()).includes("Couldn't save to Drafts"));
    const files = readdirSync(localDrafts);
    const json = files.filter((name) => name.endsWith('.json'));
    if (json.length !== 1) throw new Error(`expected one draft file, found ${files.join(', ')}`);
    const kept = JSON.parse(readFileSync(join(localDrafts, json[0]), 'utf8'));
    if (kept.draft.subject !== 'Lunch' || kept.draft.body_text !== `See you at noon.\n${SIGNATURE}`) throw new Error('the file lacks the message');

    crash();
    await app.close();

    for (const round of ['restore', 'later', 'later again']) {
      app = await openApp(application);
      h = helpers(app);
      await waitUntil('the question about the last session', async () => (await h.text('.dialog h2')) === 'Restore unsent message?', 30_000);
      if (round === 'restore') {
        await app.click(await app.find('xpath', "//*[contains(@class,'dialog-buttons')]//button[normalize-space()='Restore']"));
        await waitUntil('the composer', () => h.value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
        const back = await h.written();
        if (back !== `pat@example.com|Lunch|See you at noon.\n${SIGNATURE}`) throw new Error(`restored as ${back}`);
        await waitUntil('the attachment chip', async () => (await h.chips()).length === 1);
        if (!(await h.chips())[0].includes('report.pdf')) throw new Error(`chip: ${await h.chips()}`);
        // The file is written again under the new session, with the bytes.
        await waitUntil('the draft file written again', () => {
          const now = readdirSync(localDrafts);
          return now.filter((n) => n.endsWith('.json')).length === 1 && now.some((n) => n.endsWith('.files'));
        });
        const folder = readdirSync(localDrafts).find((name) => name.endsWith('.files'));
        const stored = readdirSync(join(localDrafts, folder));
        if (stored.length !== 1 || !readFileSync(join(localDrafts, folder, stored[0])).equals(PDF)) {
          throw new Error('the attachment bytes did not survive the crash');
        }
        crash();
        await app.close();
      } else if (round === 'later') {
        // Escape decides later: nothing is removed, nothing opens.
        await app.type(await h.element('.dialog-buttons .suggested'), ESCAPE);
        await waitUntil('the question to close', async () => (await h.text('.dialog')) === '');
        if (await h.value(`Boolean(document.querySelector('.composer:not([hidden])'))`)) throw new Error('a composer opened');
        if (readdirSync(localDrafts).filter((n) => n.endsWith('.json')).length !== 1) throw new Error('Escape removed the draft');
        crash();
        await app.close();
      } else {
        // Still offered; Discard removes it for good.
        await app.click(await app.find('xpath', "//*[contains(@class,'dialog-buttons')]//button[normalize-space()='Discard']"));
        await waitUntil('the draft file to go', () => readdirSync(localDrafts).length === 0);
        await app.close();
      }
    }
  } finally {
    await app.close();
  }
}

if (mode === 'draft-error') await crashAndRecover();
else await saveToDrafts();

const realAfter = listing(realDrafts);
if (realAfter !== realBefore) throw new Error(`the user's own drafts folder changed: ${realBefore} -> ${realAfter}`);
console.log(`drafts (${mode}): ok`);
