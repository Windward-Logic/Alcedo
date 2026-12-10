// Origin guard check: a page on the mail origin, with scripts allowed and the
// real invoke key, calls an app command and must be refused by the guard in
// lib.rs. The page is a test-only route (src-tauri/src/e2e_guard.rs). Run with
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
try {
  // Rows on screen: the app's own page can call commands.
  await waitUntil('the first rows', () => app.run("return !!document.querySelector('.row:not(.placeholder)')"), 30_000);
  if (refusals().length) failures.push('a command was refused before the probe');

  await app.run(`location.href = '${PROBE_URL}'`);
  const probe = JSON.parse(
    await waitUntil('the probe result', () => app.run('return document.body?.dataset.probe ?? null'), 30_000),
  );
  console.log(JSON.stringify(probe));
  if (probe.href !== PROBE_URL) failures.push(`the probe ran on ${probe.href}`);
  if (probe.fallback) failures.push('the call did not go over ipc:, so it carried no Origin');
  if (probe.outcome !== 'rejected: refused') failures.push(`the call was ${probe.outcome}`);
  await waitUntil('the refusal in the log', () => refusals().length, 5_000).catch(() =>
    failures.push('no "command refused" line in the app log'),
  );
} finally {
  await app.close();
}
console.log(
  failures.length ? `FAILED: ${failures.join('; ')}` : 'PASSED: the mail origin was refused and the refusal was logged',
);
process.exit(failures.length ? 1 : 0);
