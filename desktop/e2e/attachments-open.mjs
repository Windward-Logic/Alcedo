// Opening and saving the reader's attachments in the real app on mock data
// (task 6.7a; 6.7b adds the chips' clicks and menus). Every file goes to the
// recording opener (E2E_OPENED_LOG) and every save under
// ALCEDO_E2E_SAVE_DIR: nothing reaches a real program or folder. Open is a
// click on the chip, Save is the chip's menu opened with Shift+F10, Save All
// is the "Save all" button and then the menu's "Save All…"; the away-and-back
// step and the risky run's last Open still send the intent. Steps:
//   1. start-up wipes this run's opened-attachments folder (a file planted
//      there before the start goes) and nothing beside it;
//   2. the demo mail "Contract and brief attached": both chips are ready,
//      with GNOME's details and tooltips, and Save all is ready;
//   3. Open writes a private copy (0600, in a 0700 folder) named
//      <8 hex>_contract.pdf under the config folder, and only that is opened;
//   4. Save writes the same bytes under the save folder and says so;
//   5. Save All, twice, never writes over a file: _1 and _2 names;
//   6. after another message and back, the files are ready and open again;
//   7. restarted with pdf on the risky list: the last run's copy is wiped,
//      the PDF is risky, Cancel opens nothing, Enable opens it, and the next
//      Open asks no more.
// The app's own question dialog is answered by its buttons. Never a
// right-click: WebKitWebDriver's ends in a left click.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh attachments-open.mjs.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
const openedLog = process.env.E2E_OPENED_LOG;
const saveDir = process.env.ALCEDO_E2E_SAVE_DIR;
if (!configDir || !openedLog || !saveDir) throw new Error('run through run-e2e.sh: its folders are not set');
const openedFolder = join(configDir, 'opened-attachments');
const SUBJECT = 'Contract and brief attached';
// WebDriver key codes: Shift, F10, and "release all modifiers".
const SHIFT_F10 = '\uE008\uE03A\uE000';

/** The mock run's defaults (settings_store::mock_defaults), plus `extra`. */
function writeSettings(extra) {
  mkdirSync(configDir, { recursive: true });
  writeFileSync(
    join(configDir, 'settings-mock.json'),
    JSON.stringify({
      reading_pane: 'bottom',
      folder_pane_accounts: 'stacked',
      window_width: 1600,
      window_height: 900,
      message_list_mode: 'flat',
      ...extra,
    }),
  );
}

const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');
const mode = (path) => statSync(path).mode & 0o777;
const openedLines = () => readFileSync(openedLog, 'utf8').split('\n').filter(Boolean);
const failures = [];
const check = (what, ok, detail) => {
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};

function helpers(app) {
  const value = (script) => app.run(`return ${script}`);
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const clickOn = async (selector) => app.click(await app.find('css selector', selector));
  const chipPath = (name) => `//ul[contains(@class,'attachments')]//button[contains(@class,'attachment')][contains(., '${name}')]`;
  const chip = (name) => app.find('xpath', chipPath(name));
  const clickChip = async (name) => app.click(await chip(name));
  /** The chip's menu, opened from the keyboard (never a right-click). */
  const openChipMenu = async (name) => {
    await app.type(await chip(name), SHIFT_F10);
    await waitUntil('the chip menu', () => value(`Boolean(document.querySelector('.menu[role="menu"]'))`));
  };
  const menuItems = () => value(`[...document.querySelectorAll('.menu [role="menuitem"]')].map((item) => item.textContent)`);
  const chooseMenuItem = async (label) => {
    const item = await app.find('xpath', `//div[@role='menu']//button[@role='menuitem'][contains(., '${label}')]`);
    await app.click(item);
  };
  const snapshot = () => app.run(`return window.__TAURI_INTERNALS__.invoke('app_ready', {})`);
  const reader = async () => (await snapshot()).reader;
  const intent = (intent) =>
    app.run(`return window.__TAURI_INTERNALS__.invoke('intent', { intent: ${JSON.stringify(intent)} })
      .then(() => 'ok', (error) => 'refused: ' + String(error))`);
  const attachment = async (kind, name) => {
    const shown = await reader();
    const file = shown.attachments.find((a) => a.name === name);
    if (!file) throw new Error(`no ${name} in ${JSON.stringify(shown.attachments.map((a) => a.name))}`);
    return intent({ type: 'Attachment', action: { kind, message: shown.id, sha256: file.sha256 } });
  };
  const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((toast) => toast.textContent)`);
  const dialogTitle = () => text('.dialog #confirm-title');
  const clickRowWith = async (find) => {
    const index = await waitUntil(
      'a row',
      () =>
        value(`(() => {
          const rows = [...document.querySelectorAll('.row:not(.placeholder)')];
          const row = rows.find((row) => (${find})(row.querySelector('.subject-line')?.textContent ?? ''));
          return row?.getAttribute('aria-rowindex') ?? null;
        })()`),
      30_000,
    );
    await value(`document.querySelector('.row[aria-rowindex="${index}"]').scrollIntoView({ block: 'center' })`);
    await clickOn(`.row[aria-rowindex="${index}"]`);
  };
  const openTheMail = async () => {
    await clickRowWith(`(subject) => subject.includes(${JSON.stringify(SUBJECT)})`);
    await waitUntil('the mail in the reader', async () => (await text('.reader-subject')).includes(SUBJECT));
    await waitUntil('its files ready', async () => {
      const files = (await reader())?.attachments ?? [];
      return files.length === 2 && files.every((file) => file.is_ready);
    });
  };
  const openAnother = async () => {
    await clickRowWith(`(subject) => subject.length > 0 && !subject.includes(${JSON.stringify(SUBJECT)})`);
    await waitUntil('another mail in the reader', async () => !(await text('.reader-subject')).includes(SUBJECT));
  };
  return {
    value, reader, attachment, toasts, dialogTitle, clickOn, clickChip, openChipMenu, menuItems,
    chooseMenuItem, openTheMail, openAnother,
  };
}

async function firstRun() {
  // 1. Planted before the start: an earlier run's copy, and a neighbour.
  writeSettings({});
  mkdirSync(openedFolder, { recursive: true });
  writeFileSync(join(openedFolder, 'deadbeef_old.pdf'), '%PDF old');
  writeFileSync(join(configDir, 'beside.txt'), 'kept');
  const app = await openApp(application);
  try {
    const h = helpers(app);
    await waitUntil('the first list', () => h.value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
    check('the last run’s copy is wiped', !existsSync(join(openedFolder, 'deadbeef_old.pdf')), readdirSync(configDir));
    check('the file beside it stays', existsSync(join(configDir, 'beside.txt')), readdirSync(configDir));

    // 2. The chips' words, from Rust.
    await h.openTheMail();
    const shown = await h.reader();
    const [pdf, docx] = shown.attachments;
    check('the PDF chip', pdf.name === 'contract.pdf' && pdf.details.startsWith('PDF · ') && !pdf.is_risky, pdf);
    check('its tooltip', pdf.tooltip === `contract.pdf (${pdf.details})\nClick to open, right-click to save`, pdf.tooltip);
    check('the Word chip', docx.name === 'brief.docx' && !docx.is_risky, docx);
    check('Save all', JSON.stringify(shown.save_all) === JSON.stringify({ state: 'ready', tooltip: 'Save all 2 attachments to a folder' }), shown.save_all);

    const chips = await h.value(`[...document.querySelectorAll('ul.attachments button')].map((button) => ({
      name: button.textContent, title: button.title, disabled: button.disabled }))`);
    check('two chips and Save all, as buttons', chips.length === 3 && chips.every((chip) => !chip.disabled), chips);
    check('the PDF chip’s words', chips[0].name.includes('contract.pdf') && chips[0].name.includes(pdf.details), chips[0]);
    check('the PDF chip’s tooltip', chips[0].title === pdf.tooltip, chips[0]);
    check('Save all’s tooltip', chips[2].title === 'Save all 2 attachments to a folder', chips[2]);

    // 3. Open (a click on the chip): a private copy, and only it, is opened.
    await h.clickChip('contract.pdf');
    await waitUntil('the opener to be called', () => openedLines().length === 1, 15_000);
    const copy = join(openedFolder, `${pdf.sha256.slice(0, 8)}_contract.pdf`);
    check('the opened path', openedLines()[0] === copy, openedLines());
    check('the copy’s bytes', existsSync(copy) && sha256(copy) === pdf.sha256, copy);
    check('the copy is private', existsSync(copy) && mode(copy) === 0o600, existsSync(copy) && mode(copy).toString(8));
    check('its folder is private', mode(openedFolder) === 0o700, mode(openedFolder).toString(8));

    // 4. Save (the chip's menu, from the keyboard): the checked bytes under the save folder, and a toast.
    await h.openChipMenu('brief.docx');
    const items = await h.menuItems();
    check('the menu’s items', JSON.stringify(items) === JSON.stringify(['Open', 'Save to File…', 'Save All…']), items);
    check('the menu did not open the file', openedLines().length === 1, openedLines());
    await h.chooseMenuItem('Save to File');
    const brief = join(saveDir, 'brief.docx');
    await waitUntil('the saved file', () => existsSync(brief), 15_000);
    check('the saved bytes', sha256(brief) === docx.sha256, brief);
    await waitUntil('the saved toast', async () => (await h.toasts()).includes('Attachment saved'));

    // 5. Save All twice (the button, then the menu): nothing written over.
    await h.clickOn('button.attachment-save-all');
    await waitUntil('the first Save All', () => existsSync(join(saveDir, 'brief_1.docx')), 15_000);
    await waitUntil('its toast', async () => (await h.toasts()).includes('2 attachments saved'));
    await h.openChipMenu('contract.pdf');
    await h.chooseMenuItem('Save All');
    await waitUntil('the second Save All', () => existsSync(join(saveDir, 'brief_2.docx')), 15_000);
    const names = readdirSync(saveDir).sort();
    check('the saved names', JSON.stringify(names) === JSON.stringify(['brief.docx', 'brief_1.docx', 'brief_2.docx', 'contract.pdf', 'contract_1.pdf']), names);
    check('the first file kept its bytes', sha256(brief) === docx.sha256, 'changed');
    check('a Save All copy', sha256(join(saveDir, 'contract_1.pdf')) === pdf.sha256, 'changed');

    // 6. Away and back: the bytes came again with the body.
    await h.openAnother();
    await h.openTheMail();
    await h.attachment('open', 'contract.pdf');
    await waitUntil('the second open', () => openedLines().length === 2, 15_000);
    check('opened again', openedLines()[1] === copy, openedLines());
    check('no question on a safe file', (await h.dialogTitle()) === '', await h.dialogTitle());
    return copy;
  } finally {
    await app.close();
  }
}

async function riskyRun(lastCopy) {
  // 7. The same start, with pdf on the risky list.
  writeSettings({ risky_attachment_extensions: ['pdf'] });
  const app = await openApp(application);
  try {
    const h = helpers(app);
    await waitUntil('the first list', () => h.value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
    check('the first run’s copy is wiped', !existsSync(lastCopy), lastCopy);
    await h.openTheMail();
    const [pdf, docx] = (await h.reader()).attachments;
    check('the PDF is risky', pdf.is_risky && pdf.tooltip.endsWith('May be unsafe — click to enable, then open or save'), pdf);
    check('the Word file is not', !docx.is_risky, docx);
    check('the risky chip has the warning tile', await h.value(`Boolean(document.querySelector('.attachment.is-risky .tint-warning'))`), 'no tile');
    const before = openedLines().length;

    await h.clickChip('contract.pdf');
    await waitUntil('the risky question', async () => (await h.dialogTitle()) === 'This attachment may be unsafe');
    await h.clickOn('.dialog .dialog-buttons button:not(.destructive)');
    await waitUntil('the question to close', async () => (await h.dialogTitle()) === '');
    await pause(500);
    check('Cancel opens nothing', openedLines().length === before, openedLines());

    await h.clickChip('contract.pdf');
    await waitUntil('the risky question again', async () => (await h.dialogTitle()) === 'This attachment may be unsafe');
    await h.clickOn('.dialog .dialog-buttons button.destructive');
    await waitUntil('Enable to open it', () => openedLines().length === before + 1, 15_000);
    check('the enabled chip', !(await h.reader()).attachments[0].is_risky, (await h.reader()).attachments[0]);

    await h.attachment('open', 'contract.pdf');
    await waitUntil('the next open', () => openedLines().length === before + 2, 15_000);
    check('no second question', (await h.dialogTitle()) === '', await h.dialogTitle());
  } finally {
    await app.close();
  }
}

const copy = await firstRun();
await riskyRun(copy);
if (failures.length) {
  console.error(`attachments-open.mjs: ${failures.length} failed\n  ${failures.join('\n  ')}`);
  process.exit(1);
}
console.log('attachments-open.mjs: ok');
