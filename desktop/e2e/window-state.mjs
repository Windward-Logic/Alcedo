// The main window's size and maximised state between runs (task 6.9a), in
// the real app on mock data (ALCEDO_MOCK=1 ... run-e2e.sh window-state.mjs).
// The headless shell is Wayland, where an app cannot place its window: no
// place is ever saved. Nothing signs in and nothing is sent.
//
// 1. Started from a 1100x700 settings file (well inside the 1600x900 screen,
//    so the shell does not maximise it on its own), quit at once: the file
//    keeps 1100x700 and the next start opens at it (the size used to grow by
//    GTK's shadow and title bar at each start).
// 2. Resized to 1200x750, then maximised, then quit: the file says maximised
//    and keeps the normal size 1200x750.
// 3. Started again: maximised. Un-maximised: back at 1200x750. Quit: the
//    file says not maximised.
// Each quit is a real close request (Alt+F4 through the headless shell), so
// the app ends as a person ends it and saves on its way out.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { fakeDesktop, openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
const sandbox = process.env.ALCEDO_E2E_SANDBOX;
if (!configDir || !sandbox) throw new Error('run through run-e2e.sh inside e2e/headless.sh');
const settingsFile = join(configDir, 'settings-mock.json');
mkdirSync(configDir, { recursive: true });
writeFileSync(settingsFile, JSON.stringify({ window_width: 1100, window_height: 700 }));
/** What the file keeps of the window. */
const stored = () => {
  const settings = JSON.parse(readFileSync(settingsFile, 'utf8'));
  return {
    size: `${settings.window_width}x${settings.window_height}`,
    maximized: settings.window_maximized,
    place: [settings.window_x, settings.window_y].join(),
  };
};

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

/** The page's size (the window's, without GTK's frame), as "WxH". */
const pageSize = async (app) => (await app.run('return `${window.innerWidth}x${window.innerHeight}`'));

/** Start the app and wait for the folder pane and a settled first size. */
async function start() {
  const app = await openApp(application);
  await waitUntil(
    'the folder pane',
    async () => (await app.run(`return document.querySelectorAll('.folder-tree .folder-name').length`)) > 0,
    30_000,
  );
  return app;
}

/** Close the window as a person does (close to tray is off) and wait for the app to end. */
async function quit(app) {
  await fakeDesktop('CloseFocusedWindow');
  await waitUntil('the app to end', () => appPids().length === 0, 15_000);
  await app.close();
}

// 1. A start and a quit change nothing.
let app = await start();
try {
  expect('first start', await pageSize(app), '1100x700');
  await quit(app);
  expect('file after a quit with no change', stored().size, '1100x700');
} finally {
  await app.close();
}

// 2. Resize, maximise, quit.
app = await start();
try {
  expect('second start', await pageSize(app), '1100x700');
  await app.request('POST', '/window/rect', { width: 1200, height: 750 });
  await waitUntil('the resize', async () => (await pageSize(app)) === '1200x750');
  await app.request('POST', '/window/maximize', {});
  await waitUntil('the maximise', async () => (await pageSize(app)).startsWith('1600x'));
  await quit(app);
  const file = stored();
  expect('file says maximised', file.maximized, true);
  expect('file keeps the normal size', file.size, '1200x750');
  expect('no place on Wayland', file.place, ',');
} finally {
  await app.close();
}

// 3. Back maximised; un-maximised it has its normal size again.
app = await start();
try {
  await waitUntil('a maximised start', async () => (await pageSize(app)).startsWith('1600x'));
  // WebDriver's Set Window Rect with no size or place only restores the window.
  await app.request('POST', '/window/rect', {});
  await waitUntil('the window to come out of maximised', async () => !(await pageSize(app)).startsWith('1600x'));
  expect('un-maximised', await pageSize(app), '1200x750');
  await quit(app);
  const file = stored();
  expect('file after un-maximising', file.maximized, false);
  expect('file size after un-maximising', file.size, '1200x750');
  expect('still no place on Wayland', file.place, ',');
} finally {
  await app.close();
}

if (failures.length > 0) {
  console.error(`window-state.mjs FAILED:\n  ${failures.join('\n  ')}`);
  process.exit(1);
}
console.log('window-state.mjs passed');
