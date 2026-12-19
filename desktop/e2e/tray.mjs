// Tray and close to tray (task 6.3) in the real app, on mock data
// (ALCEDO_MOCK=1 ... run-e2e.sh tray.mjs). The app's real ksni tray talks to
// run-e2e.sh's fake tray watcher on the private bus; nothing signs in and
// nothing is sent.
//
// 1. Close to tray is off: no tray item. Switched on in Preferences: the item
//    registers, with "Show Alcedo" and "Quit", the unread count in its title
//    and the unread overlay.
// 2. A real close request (Alt+F4 through the headless shell) hides the main
//    window; the app and its item stay. "Show Alcedo" brings the window back.
// 3. Switched off: the item goes; on again: it comes back.
// 4. "Quit" in the tray's menu ends the app and takes the item away; the
//    settings file keeps the setting on.
// 5. Started again on that file: the item is there from the start. Switched
//    off, a close request ends the app, as it always has.
import { execFile } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';

import { desktopBusRecords, fakeDesktop, gv, openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
const sandbox = process.env.ALCEDO_E2E_SANDBOX;
if (!configDir || !sandbox) throw new Error('run through run-e2e.sh inside e2e/headless.sh');
const settingsFile = join(configDir, 'settings-mock.json');
const stored = () => JSON.parse(readFileSync(settingsFile, 'utf8'));

const run = promisify(execFile);
const failures = [];
const expect = (what, got, wanted) => {
  if (got !== wanted) failures.push(`${what}: ${JSON.stringify(got)}, wanted ${JSON.stringify(wanted)}`);
};

/** This run's app processes (its binary, in this sandbox), never another. */
const appPids = () =>
  readdirSync('/proc')
    .filter((entry) => /^\d+$/.test(entry))
    .filter((pid) => {
      try {
        return (
          readFileSync(`/proc/${pid}/comm`, 'utf8').trim() === 'alcedo-desktop' &&
          readFileSync(`/proc/${pid}/environ`, 'utf8').split('\0').includes(`ALCEDO_E2E_SANDBOX=${sandbox}`)
        );
      } catch {
        return false; // gone meanwhile, or not ours to read
      }
    });

/** Registered tray items, as "service path". */
const items = async () => [...(await fakeDesktop('Items')).matchAll(/'([^']*)'/g)].map((match) => match[1]);
const property = async (item, name) => {
  const [service, path] = item.split(' ');
  const { stdout } = await run(
    'gdbus',
    ['call', '--session', '--dest', service, '--object-path', path, '--method',
      'org.freedesktop.DBus.Properties.Get', 'org.kde.StatusNotifierItem', name],
    { timeout: 10_000 },
  );
  return stdout.trim();
};
const registrations = () => desktopBusRecords('tray-register').length;
const unregistrations = () => desktopBusRecords('tray-unregister').length;
/** Click an item of the tray's menu (1 Show Alcedo, 2 Quit), as the panel would. */
const clickMenu = (item, id) => fakeDesktop('MenuEvent', gv.s(item.split(' ')[0]), gv.s('/MenuBar'), gv.i(id));

/** Helpers bound to one app session. */
function screen(app) {
  const value = (expression) => app.run(`return ${expression}`);
  const PREFS = '.prefs-dialog';
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const isOpen = () => value(`Boolean(document.querySelector('${PREFS}'))`);
  const toggle = `${PREFS} button[role="switch"][aria-label="Close to tray"]`;
  return {
    value,
    visibility: () => value('document.visibilityState'),
    async ready() {
      await waitUntil(
        'the folder pane',
        async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0,
        30_000,
      );
    },
    /** Set Close to tray in Preferences (General), then close Preferences. */
    async setCloseToTray(on) {
      await app.click(await app.find('css selector', 'button[aria-label="Main Menu"]'));
      await app.click(await waitUntil('Preferences in the menu', () => app.find('xpath', menuItem('Preferences')).catch(() => null)));
      await waitUntil('the Preferences window', isOpen);
      const shown = () => value(`document.querySelector('${toggle}')?.getAttribute('aria-checked') ?? null`);
      await waitUntil('the Close to tray row', async () => (await shown()) !== null);
      if ((await shown()) !== String(on)) await app.click(await app.find('css selector', toggle));
      await waitUntil(`Close to tray ${on ? 'on' : 'off'}`, async () => (await shown()) === String(on));
      await waitUntil('the settings file', () => stored().close_to_tray === on);
      await app.click(await app.find('css selector', `${PREFS} .round-close`));
      await waitUntil('Preferences to close', async () => !(await isOpen()));
    },
  };
}

// 1-4.
let app = await openApp(application);
try {
  const page = screen(app);
  await page.ready();
  expect('tray items while Close to tray is off', (await items()).length, 0);

  await page.setCloseToTray(true);
  await waitUntil('the tray item to register', async () => (await items()).length === 1);
  const [item] = await items();
  expect('registrations', registrations(), 1);
  expect('the menu', await fakeDesktop('MenuLabels', gv.s(item.split(' ')[0]), gv.s('/MenuBar')), "(['1:Show Alcedo', '2:Quit'],)");
  expect('the item id', await property(item, 'Id'), "(<'email.alcedo.Desktop'>,)");
  const title = await waitUntil('the unread count in the title', async () => {
    const text = await property(item, 'Title');
    return /^\(<'Alcedo \(\d+ unread\)'>,\)$/.test(text) && text;
  });
  console.log(`tray title: ${title}`);
  expect('the overlay', await property(item, 'OverlayIconName'), "(<'mail-unread-symbolic'>,)");

  // 2. A real close request.
  expect('visible before the close', await page.visibility(), 'visible');
  await fakeDesktop('CloseFocusedWindow');
  await waitUntil('the main window to hide', async () => (await page.visibility()) === 'hidden');
  expect('app processes while hidden', appPids().length, 1);
  expect('the item while hidden', (await items()).join(), item);
  await clickMenu(item, 1);
  await waitUntil('Show Alcedo to bring the window back', async () => (await page.visibility()) === 'visible');

  // 3. Off, then on again, live.
  await page.setCloseToTray(false);
  await waitUntil('the item to go', async () => (await items()).length === 0);
  expect('unregistrations after off', unregistrations(), 1);
  await page.setCloseToTray(true);
  await waitUntil('the item to come back', async () => (await items()).length === 1);
  expect('registrations after on', registrations(), 2);

  // 4. Quit from the tray's menu.
  const [again] = await items();
  await clickMenu(again, 2);
  await waitUntil('the app to end', () => appPids().length === 0, 15_000);
  await waitUntil('the item to go with it', () => unregistrations() === 2);
  expect('the file keeps Close to tray', stored().close_to_tray, true);
} finally {
  await app.close();
}

// 5. Started again: the tray is there from the start; off, a close ends the app.
app = await openApp(application);
try {
  const page = screen(app);
  await page.ready();
  await waitUntil('the tray item at start', async () => (await items()).length === 1);
  expect('registrations at the second start', registrations(), 3);
  await page.setCloseToTray(false);
  await waitUntil('the item to go', async () => (await items()).length === 0);
  await fakeDesktop('CloseFocusedWindow');
  await waitUntil('the close to end the app', () => appPids().length === 0, 15_000);
} finally {
  await app.close();
}

expect('close requests pressed', desktopBusRecords('close-keys').length, 2);
const menuErrors = desktopBusRecords('menu-event').filter((record) => record.error && record.item !== 2);
expect('menu clicks that failed', menuErrors.length, 0);

if (failures.length) {
  console.error(`FAILED:\n- ${failures.join('\n- ')}`);
  process.exit(1);
}
console.log('PASSED: the tray follows Close to tray live, a close hides the window, Show brings it back, Quit ends the app');
