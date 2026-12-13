// The folder pane's account picker in the real app on mock data (task 5.11a).
// The script writes its own settings file with `folder_pane_accounts: picker`
// (a demo run starts stacked), then:
//   - the pane shows the switcher with the first account, the count caption,
//     that account's folders only, no account headings and no footer button;
//   - the popover lists the three accounts with a check on the current one,
//     Escape closes it, and Add Account opens the add-account dialog;
//   - choosing Carol opens her Inbox and the pane shows her folders;
//   - after Everything is chosen (so the saved folder no longer names an
//     account) the settings file still holds `last_account`, and after a
//     restart the same account is chosen and Everything is still the view.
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

// Without GNOME's "Folders" group heading, which task 5.11b builds.
const ALICE_FOLDERS = ['Inbox', 'Trash', 'Projects', 'Home', 'Work', '[Gmail]', 'Drafts', 'Sent', 'Junk'];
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

await run();
console.log('picker: ok');
