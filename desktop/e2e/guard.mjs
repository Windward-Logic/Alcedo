// Origin guard check: a page on the mail origin, with scripts allowed and the
// real invoke key, calls an app command and must be refused by the guard in
// lib.rs, first in a composer window of its own (task 3.10), then in the main
// window. The page is a test-only route (src-tauri/app/src/e2e_guard.rs). Run with
// run-guard.sh.
import { readFileSync } from 'node:fs';
import { stripVTControlCharacters } from 'node:util';
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const PROBE_URL = 'alcedo-mail://localhost/msg/e2e-guard';

const refusals = () =>
  stripVTControlCharacters(readFileSync(process.env.E2E_APP_LOG, 'utf8'))
    .split('\n')
    .filter((line) => line.includes('command refused') && line.includes('window_frame'));

const app = await openApp(application);
let failures = [];

/** Load the probe in the window in front; `count` refusals are then logged. */
async function probeHere(where, count) {
  await app.run(`location.href = '${PROBE_URL}'`);
  const probe = JSON.parse(
    await waitUntil(`the probe result in ${where}`, () => app.run('return document.body?.dataset.probe ?? null'), 30_000),
  );
  console.log(where, JSON.stringify(probe));
  if (probe.href !== PROBE_URL) failures.push(`${where}: the probe ran on ${probe.href}`);
  if (probe.fallback) failures.push(`${where}: the call did not go over ipc:, so it carried no Origin`);
  if (probe.outcome !== 'rejected: refused') failures.push(`${where}: the call was ${probe.outcome}`);
  await waitUntil(`the refusal in the log for ${where}`, () => refusals().length >= count, 5_000).catch(() =>
    failures.push(`${where}: no "command refused" line in the app log`),
  );
}

try {
  // Rows on screen: the app's own page can call commands.
  await waitUntil('the first rows', () => app.run("return !!document.querySelector('.row:not(.placeholder)')"), 30_000);
  await waitUntil('Compose to come on', () => app.run(`return document.querySelector('.rail-button[aria-label="Compose"]')?.disabled === false`), 30_000);
  if (refusals().length) failures.push('a command was refused before the probe');

  // A message in a window of its own: the same guard holds there.
  const main = await app.request('GET', '/window');
  await app.run(`document.querySelector('.rail-button[aria-label="Compose"]').click()`);
  await waitUntil('the composer', () => app.run(`return !!document.querySelector('.composer:not([hidden])')`));
  await app.run(`document.querySelector('.composer button[aria-label="Open in New Window"]').click()`);
  const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await app.request('POST', '/window', { handle: own });
  await waitUntil('the message in its window', () => app.run(`return !!document.querySelector('.composer:not([hidden])')`), 15_000);
  await probeHere('the composer window', 1);

  await app.request('POST', '/window', { handle: main });
  await probeHere('the main window', 2);
} finally {
  await app.close();
}
console.log(
  failures.length
    ? `FAILED: ${failures.join('; ')}`
    : 'PASSED: the mail origin was refused in a composer window and in the main window, and each refusal was logged',
);
process.exit(failures.length ? 1 : 0);
