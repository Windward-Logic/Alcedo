// The folder pane's account picker in the real app on mock data (task 5.11a),
// then its stacked layout (task 5.11b). The script writes its own settings
// file with `folder_pane_accounts: picker` (a demo run starts stacked), then:
//   - the pane shows the switcher with the first account, the count caption,
//     that account's folders only, no account headings and no footer button;
//   - the popover lists the three accounts with a check on the current one,
//     Escape closes it, and Add Account opens the add-account dialog;
//   - choosing Carol opens her Inbox and the pane shows her folders;
//   - after Everything is chosen (so the saved folder no longer names an
//     account) the settings file still holds `last_account`, and after a
//     restart the same account is chosen and Everything is still the view.
// Then it writes the file again with `stacked`:
//   - Carol's heading dragged onto Alice's goes first, and the order is saved;
//   - Bob hidden from his heading's menu goes under "Hidden Accounts (1)",
//     which opens on a click; "Unhide Account" brings him back;
//   - Alice's "Folders" group closes and is saved;
//   - the divider dragged far past its edge stops at 560, saved once the
//     drag ends;
//   - after a restart the order, the closed group and the width are kept.
// WebKitWebDriver cannot carry a drag to its drop and its right-click ends in
// a left click, so the drag events and the right-click are made in the page.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh picker.mjs.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
mkdirSync(configDir, { recursive: true });
const settingsFile = join(configDir, 'settings-mock.json');
// The mock run's layout (settings_store::mock_defaults), but picker.
writeFileSync(
  settingsFile,
  JSON.stringify({
    reading_pane: 'right',
    folder_pane_accounts: 'picker',
    window_width: 1600,
    window_height: 900,
    message_list_mode: 'flat',
  }),
);
const saved = () => JSON.parse(readFileSync(settingsFile, 'utf8'));

// GNOME's order: the system folders, then the "Folders" group with Alice's own.
const ALICE_FOLDERS = ['Inbox', 'Trash', '[Gmail]', 'Drafts', 'Sent', 'Junk', 'Folders', 'Projects', 'Home', 'Work'];
const BOB_FOLDERS = ['Inbox', 'Drafts', 'Sent', 'Junk', 'Trash'];
const CAROL_FOLDERS = ['Inbox', 'Drafts', 'Sent', 'Archive', 'Junk', 'Trash'];
const row = (name) => `//*[@role="menuitemradio"][.//*[contains(@class,"switcher-name")][.="${name}"]]`;

async function run() {
  let app = await openApp(application);
  try {
    const value = (script) => app.run(`return ${script}`);
    const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
    const names = () =>
      value(`[...document.querySelectorAll('.folder-tree .folder-name')].map((n) => n.textContent)`);
    const selectedFolder = () => text('.folder.selected .folder-name');
    const switcherName = () => text('.switcher-name');
    const clickOn = async (selector) => app.click(await app.find('css selector', selector));
    const clickRow = async (name) => {
      // Re-found on every call: the popover is redrawn by each patch.
      await app.click(await waitUntil(`the ${name} row`, () => app.find('xpath', row(name)).catch(() => null)));
    };
    const openPopover = async () => {
      await clickOn('.switcher-button');
      await waitUntil('the popover', async () => (await value(`document.querySelectorAll('[role=menuitemradio]').length`)) === 3);
    };
    const namesAre = async (what, wanted) => {
      try {
        await waitUntil(what, async () => JSON.stringify(await names()) === JSON.stringify(wanted));
      } catch (error) {
        throw new Error(`${error.message}; the pane lists ${JSON.stringify(await names())}`, { cause: error });
      }
    };

    // 1. The first account, drawn as GNOME's picker layout.
    await waitUntil('the switcher', async () => (await switcherName()) === 'Alice Gmail', 30_000);
    await namesAre("Alice's folders", ALICE_FOLDERS);
    if ((await text('.switcher-caption')) !== '3 accounts') throw new Error(`caption: ${await text('.switcher-caption')}`);
    if ((await value(`document.querySelectorAll('.account-header, .pane-footer').length`)) !== 0) {
      throw new Error('the picker layout shows an account heading or the footer button');
    }

    // 2. The popover: three accounts, a check on the current one, Escape.
    await openPopover();
    const checks = await value(
      `[...document.querySelectorAll('[role=menuitemradio]')].map((r) => r.getAttribute('aria-checked'))`,
    );
    if (checks.join() !== 'true,false,false') throw new Error(`checks: ${checks}`);
    await app.run(`document.querySelector('[role=menu]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await waitUntil('the popover to close', async () => (await value(`document.querySelector('[role=menu]') === null`)));

    // 3. Add Account opens the add-account dialog.
    await clickOn('.switcher-button');
    await app.click(await waitUntil('Add Account', () => app.find('xpath', '//*[@role="menuitem"][.//*[.="Add Account"]]').catch(() => null)));
    await waitUntil('the add-account dialog', () => value(`document.querySelector('.add-account-dialog') !== null`));
    await app.run(`document.querySelector('.add-account-dialog').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await waitUntil('the dialog to close', () => value(`document.querySelector('.add-account-dialog') === null`));

    // 4. Choose Bob, then Carol: each opens the account's Inbox and its folders.
    await openPopover();
    await clickRow('Bob Outlook');
    await waitUntil("Bob's pane", async () => (await switcherName()) === 'Bob Outlook' && (await selectedFolder()) === 'Inbox');
    await namesAre("Bob's folders", BOB_FOLDERS);
    await openPopover();
    await clickRow('Carol Yahoo');
    await waitUntil("Carol's pane", async () => (await switcherName()) === 'Carol Yahoo' && (await selectedFolder()) === 'Inbox');
    await namesAre("Carol's folders", CAROL_FOLDERS);
    await waitUntil('the status bar to name the account', async () => (await text('.status-folder')).includes('Carol'));

    // 5. Everything is chosen, so the saved folder names no account; the
    // account must still be saved on its own.
    await clickOn('.everything');
    await waitUntil('Everything on screen', () => value(`document.querySelector('.everything.selected') !== null`));
    await waitUntil('the settings file to say Everything', () => saved().last_folder?.kind === 'everything');
    const carol = saved().last_account;
    if (!carol || typeof carol !== 'string') throw new Error(`last_account was not saved: ${JSON.stringify(saved().last_account)}`);
    if ((await switcherName()) !== 'Carol Yahoo') throw new Error('the switcher left Carol when Everything was chosen');
  } finally {
    await app.close();
  }

  // 6. A restart: the same account is chosen, on Everything.
  const before = saved().last_account;
  app = await openApp(application);
  try {
    const value = (script) => app.run(`return ${script}`);
    await waitUntil('Carol after the restart', async () => (await value(`document.querySelector('.switcher-name')?.textContent ?? ''`)) === 'Carol Yahoo', 30_000);
    const shown = () => value(`[...document.querySelectorAll('.folder-tree .folder-name')].map((n) => n.textContent)`);
    try {
      await waitUntil("Carol's folders", async () => JSON.stringify(await shown()) === JSON.stringify(CAROL_FOLDERS));
    } catch (error) {
      throw new Error(`${error.message}; the pane lists ${JSON.stringify(await shown())}`, { cause: error });
    }
    if (!(await value(`document.querySelector('.everything.selected') !== null`))) throw new Error('Everything is not the view after the restart');
    if (saved().last_account !== before) throw new Error('the restart changed last_account');
  } finally {
    await app.close();
  }
}

/** The stacked layout (task 5.11b). */
async function runStacked() {
  writeFileSync(
    settingsFile,
    JSON.stringify({
      reading_pane: 'right',
      folder_pane_accounts: 'stacked',
      window_width: 1600,
      window_height: 900,
      message_list_mode: 'flat',
    }),
  );
  let app = await openApp(application);
  try {
    const value = (script) => app.run(`return ${script}`);
    const headings = () => value(`[...document.querySelectorAll('.account')].map((s) => s.getAttribute('aria-label'))`);
    const headingsAre = async (what, wanted) => {
      try {
        await waitUntil(what, async () => JSON.stringify(await headings()) === JSON.stringify(wanted));
      } catch (error) {
        throw new Error(`${error.message}; the pane shows ${JSON.stringify(await headings())}`, { cause: error });
      }
    };
    const header = (name) => `.account[aria-label="${name}"] .account-header`;
    const rightClick = (selector) =>
      app.run(`
        const target = document.querySelector('${selector}');
        const { x, y } = target.getBoundingClientRect();
        target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: x + 40, clientY: y + 10 }));
        return 1;`);
    const menuItem = async (label) => {
      await waitUntil(`the menu item ${label}`, () =>
        value(`[...document.querySelectorAll('.menu button')].some((b) => b.textContent === '${label}')`),
      );
      await app.click(await app.find('xpath', `//button[@role="menuitem"][.="${label}"]`));
    };

    await headingsAre('the three accounts', ['Alice Gmail', 'Bob Outlook', 'Carol Yahoo']);

    // 7. Carol's heading dropped on Alice's.
    const taken = await app.run(`
      const data = new DataTransfer();
      const fire = (selector, type) => {
        const event = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data });
        return !document.querySelector(selector).dispatchEvent(event);
      };
      fire('${header('Carol Yahoo')}', 'dragstart');
      const taken = fire('${header('Alice Gmail')}', 'dragover');
      fire('${header('Alice Gmail')}', 'drop');
      fire('${header('Carol Yahoo')}', 'dragend');
      return taken;`);
    if (!taken) throw new Error("Alice's heading did not take the drag");
    await headingsAre('Carol first', ['Carol Yahoo', 'Alice Gmail', 'Bob Outlook']);
    await waitUntil('the order to be saved', () => saved().account_order?.length === 3);
    const order = saved().account_order;

    // 8. Hide Bob, open the hidden area, unhide him.
    await rightClick(header('Bob Outlook'));
    await menuItem('Hide Account');
    await headingsAre('Bob hidden', ['Carol Yahoo', 'Alice Gmail']);
    const hiddenRow = () => value(`document.querySelector('.hidden-accounts .folder-name')?.textContent ?? ''`);
    await waitUntil('the hidden area', async () => (await hiddenRow()) === 'Hidden Accounts (1)');
    await waitUntil('Bob saved as hidden', () => saved().hidden_accounts?.length === 1);
    if (saved().hidden_accounts[0] !== order[2]) throw new Error('the saved hidden account is not Bob');
    await app.click(await app.find('css selector', '.hidden-accounts'));
    await headingsAre('Bob under the open area', ['Carol Yahoo', 'Alice Gmail', 'Bob Outlook']);
    await rightClick(header('Bob Outlook'));
    await menuItem('Unhide Account');
    await waitUntil('no hidden area', async () => (await hiddenRow()) === '');
    await headingsAre('Bob back in his place', ['Carol Yahoo', 'Alice Gmail', 'Bob Outlook']);
    await waitUntil('nothing saved as hidden', () => saved().hidden_accounts?.length === 0);

    // 9. Alice's "Folders" group closes.
    const aliceRows = () =>
      value(`[...document.querySelectorAll('.account[aria-label="Alice Gmail"] .folder-name')].map((n) => n.textContent)`);
    await app.click(
      await app.find('xpath', `//*[@aria-label="Alice Gmail"]//button[contains(@class,"folder-button")][.//*[.="Folders"]]`),
    );
    await waitUntil('the group closed', async () => !(await aliceRows()).includes('Projects'));
    if (!(await aliceRows()).includes('Folders')) throw new Error('the closed group lost its row');
    await waitUntil('the closed group saved', () => saved().collapsed_personal_folders?.length === 1);

    // 10. The divider dragged far past its right edge.
    const paneWidth = () => value(`Math.round(document.querySelector('.folder-pane').getBoundingClientRect().width)`);
    const divider = await app.find('css selector', '.pane-divider');
    await app.request('POST', '/actions', {
      actions: [
        {
          type: 'pointer',
          id: 'mouse',
          actions: [
            { type: 'pointerMove', origin: { 'element-6066-11e4-a52e-4f735466cecf': divider }, x: 0, y: 0 },
            { type: 'pointerDown', button: 0 },
            { type: 'pointerMove', origin: 'pointer', x: 400, y: 0, duration: 100 },
            { type: 'pointerMove', origin: 'pointer', x: 400, y: 0, duration: 100 },
            { type: 'pointerUp', button: 0 },
          ],
        },
      ],
    });
    await waitUntil('the width saved', () => saved().folder_pane_width === 560);
    await waitUntil('the pane at 560', async () => (await paneWidth()) === 560);
  } finally {
    await app.close();
  }

  // 11. A restart keeps the order, the closed group and the width.
  app = await openApp(application);
  try {
    const value = (script) => app.run(`return ${script}`);
    const headings = () => value(`[...document.querySelectorAll('.account')].map((s) => s.getAttribute('aria-label'))`);
    await waitUntil(
      'the saved order after the restart',
      async () => JSON.stringify(await headings()) === JSON.stringify(['Carol Yahoo', 'Alice Gmail', 'Bob Outlook']),
      30_000,
    );
    const aliceRows = await value(
      `[...document.querySelectorAll('.account[aria-label="Alice Gmail"] .folder-name')].map((n) => n.textContent)`,
    );
    if (!aliceRows.includes('Folders') || aliceRows.includes('Projects')) throw new Error(`Alice's rows: ${aliceRows}`);
    const width = await value(`Math.round(document.querySelector('.folder-pane').getBoundingClientRect().width)`);
    if (width !== 560) throw new Error(`the pane is ${width} wide after the restart`);
  } finally {
    await app.close();
  }
}

await run();
await runStacked();
console.log('picker: ok');
