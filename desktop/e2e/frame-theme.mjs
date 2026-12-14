// The window frame follows the Theme setting (task 6.9b), in the real app on
// mock data, with the fake desktop bus's colour-scheme portal on dark
// (ALCEDO_MOCK=1 ALCEDO_E2E_COLOR_SCHEME=dark ... run-e2e.sh frame-theme.mjs).
//
// The page's `prefers-color-scheme` is what the window toolkit's dark
// preference says, so it shows whether the frame was forced or follows the
// desktop. The settings file starts on System, on a dark desktop.
// 1. First look: the page is dark at once and the frame follows the desktop.
// 2. Light forces light (page and frame); Dark forces dark; System after
//    either goes back to the desktop's dark: the force is not left behind.
// 3. The desktop turns light while System is chosen: the page follows. With
//    Dark forced, the desktop turning dark and light again moves nothing.
// 4. A message in a window of its own has the same frame as the main window.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { fakeDesktop, gv, openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
if (process.env.ALCEDO_E2E_COLOR_SCHEME !== 'dark') throw new Error('run with ALCEDO_E2E_COLOR_SCHEME=dark');
mkdirSync(configDir, { recursive: true });
writeFileSync(join(configDir, 'settings-mock.json'), JSON.stringify({ color_scheme: 'system' }));

const DARK = 1;
const LIGHT = 2;
const app = await openApp(application);
const failures = [];
try {
  const value = (expression) => app.run(`return ${expression}`);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  /** The page's theme, and what the toolkit says the frame prefers. */
  const look = () =>
    value(`({ theme: document.documentElement.dataset.theme ?? null, frameDark: matchMedia('(prefers-color-scheme: dark)').matches })`);
  const chooseTheme = async (label) => {
    await app.click(await app.find('css selector', 'button[aria-label="Main Menu"]'));
    await app.click(await byXpath(`${label} in the main menu`, `//button[@role="menuitemradio"][.//*[contains(@class,"menu-label")][.="${label}"]]`));
  };
  const reaches = (what, theme, frameDark) =>
    waitUntil(what, async () => {
      const seen = await look();
      return seen.theme === theme && seen.frameDark === frameDark ? seen : null;
    }, 15_000).catch(async () => {
      failures.push(`${what}: ${JSON.stringify(await look())}`);
    });

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);
  const main = await app.request('GET', '/window');

  // 1. System on a dark desktop.
  await reaches('System on a dark desktop', 'dark', true);

  // 2. Forced, then System again.
  await chooseTheme('Light');
  await reaches('Light forced', 'light', false);
  await chooseTheme('System');
  await reaches('System after Light, dark desktop', 'dark', true);
  await chooseTheme('Dark');
  await reaches('Dark forced', 'dark', true);
  await chooseTheme('Light');
  await reaches('Light forced again', 'light', false);
  await chooseTheme('System');
  await reaches('System after Light again', 'dark', true);

  // 3. The desktop switches.
  await fakeDesktop('SetColorScheme', gv.u(LIGHT));
  await reaches('System follows the desktop to light', 'light', false);
  await fakeDesktop('SetColorScheme', gv.u(DARK));
  await reaches('System follows the desktop to dark', 'dark', true);
  await chooseTheme('Light');
  await reaches('Light forced, dark desktop', 'light', false);
  await fakeDesktop('SetColorScheme', gv.u(LIGHT));
  await fakeDesktop('SetColorScheme', gv.u(DARK));
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await reaches('Light holds through desktop switches', 'light', false);
  await chooseTheme('Dark');
  await reaches('Dark forced', 'dark', true);
  await fakeDesktop('SetColorScheme', gv.u(LIGHT));
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await reaches('Dark holds through a switch to light', 'dark', true);
  await chooseTheme('System');
  await reaches('System after Dark, light desktop', 'light', false);
  await fakeDesktop('SetColorScheme', gv.u(DARK));
  await reaches('System follows the desktop to dark again', 'dark', true);

  // 4. A window of its own.
  await chooseTheme('Light');
  await reaches('Light forced', 'light', false);
  await app.click(await app.find('css selector', '.rail-button[aria-label="Compose"]'));
  await waitUntil('the composer', async () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await app.click(await app.find('css selector', '.composer button[aria-label="Open in New Window"]'));
  const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await app.request('POST', '/window', { handle: own });
  await reaches('the pop-out in Light', 'light', false);
  await app.request('POST', '/window', { handle: main });
  await chooseTheme('System');
  await app.request('POST', '/window', { handle: own });
  await reaches('the pop-out on System', 'dark', true);
} finally {
  await app.close();
}
if (failures.length) {
  console.error(failures.join('\n'));
  process.exit(1);
}
console.log('PASSED');
