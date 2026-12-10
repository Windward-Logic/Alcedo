// Long-list check on ALCEDO_MOCK=large (50,000 rows): scrolls the list from
// top to bottom and back, and reports how many row elements exist, the
// longest gap between animation frames while scrolling, and the app's memory
// before and after. Then it sorts by sender and scrolls again. Run with
// run-e2e.sh large.mjs.
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);

const pgrep = (...args) => execFileSync('pgrep', args, { encoding: 'utf8' }).split('\n').filter(Boolean);

/** Resident memory of the app and the processes it started (its web
 * process), MiB. Other WebKit apps on the machine are not counted. */
function memoryMiB() {
  const app = pgrep('-n', '-f', 'target/[a-z]+/alcedo-desktop$');
  const pids = [...app, ...app.flatMap((pid) => { try { return pgrep('-P', pid); } catch { return []; } })];
  let kib = 0;
  for (const pid of pids) {
    try {
      const line = readFileSync(`/proc/${pid}/status`, 'utf8').split('\n').find((l) => l.startsWith('VmRSS:'));
      kib += Number(line?.split(/\s+/)[1] ?? 0);
    } catch {
      // The process ended between pgrep and the read.
    }
  }
  return Math.round(kib / 1024);
}

const app = await openApp(application);
try {
  await waitUntil('rows', () => app.run("return document.querySelectorAll('.row:not(.placeholder)').length > 0"), 30_000);
  await pause(1000);
  const before = memoryMiB();
  // Scroll in steps, one per animation frame, and time the frames.
  const scrollDownAndUp = () => app.run(`
    const list = document.querySelector('.list-scroll');
    return new Promise((resolve) => {
      const end = list.scrollHeight - list.clientHeight;
      const step = Math.ceil(end / 600);
      let worst = 0, last = performance.now(), maxRows = 0, down = true;
      const tick = (now) => {
        worst = Math.max(worst, now - last); last = now;
        maxRows = Math.max(maxRows, list.querySelectorAll('.row-slot').length);
        list.scrollTop = down ? Math.min(end, list.scrollTop + step) : Math.max(0, list.scrollTop - step);
        if (down && list.scrollTop >= end) down = false;
        if (!down && list.scrollTop <= 0) {
          resolve({ total: list.getAttribute('aria-rowcount') ?? document.querySelector('[aria-rowcount]').getAttribute('aria-rowcount'), worstFrameMs: Math.round(worst), maxRowElements: maxRows });
          return;
        }
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });`);
  // Twice: memory that keeps growing on the second pass would be a leak.
  const result = await scrollDownAndUp();
  await pause(1000);
  const afterFirstPass = memoryMiB();
  const second = await scrollDownAndUp();
  result.worstFrameMs = Math.max(result.worstFrameMs, second.worstFrameMs);
  result.maxRowElements = Math.max(result.maxRowElements, second.maxRowElements);
  // At the bottom, the last row must have arrived from Rust.
  await app.run("const l = document.querySelector('.list-scroll'); l.scrollTop = l.scrollHeight;");
  const lastRow = await waitUntil('the last row', () =>
    app.run("return document.querySelector('.row[aria-rowindex=\"50000\"]:not(.placeholder)')?.textContent ?? null"),
  );
  await pause(1000);
  const after = memoryMiB();

  // Sorted by sender: how long until the first row on screen is the new one,
  // then the same scrolling.
  await app.run("document.querySelector('.list-scroll').scrollTop = 0;");
  const sender = (row) => app.run(`return document.querySelector('.row[aria-rowindex="${row}"] .col-from')?.textContent ?? null`);
  await waitUntil('the first row', () => sender(1));
  const started = Date.now();
  await app.click(await app.find('css selector', '.list-header .col-from .header-button'));
  // Newest first alternates between senders; sorted, neighbours share one.
  const first = await waitUntil('rows in sender order', async () => {
    const [one, two, three] = [await sender(1), await sender(2), await sender(3)];
    return one && one === two && two === three ? one : null;
  });
  const sortBySenderMs = Date.now() - started;
  const sorted = await scrollDownAndUp();
  await app.run("const l = document.querySelector('.list-scroll'); l.scrollTop = l.scrollHeight;");
  const lastSender = await waitUntil('the last row', () =>
    app.run("return document.querySelector('.row[aria-rowindex=\"50000\"] .col-from')?.textContent ?? null"),
  );
  if (first.toLowerCase() > lastSender.toLowerCase()) throw new Error(`not sorted: ${first} to ${lastSender}`);

  console.log(JSON.stringify({
    ...result,
    lastRowLoaded: Boolean(lastRow),
    memoryMiB: { before, afterFirstPass, afterSecondPass: after, afterSorting: memoryMiB() },
    sortedBySender: { sortBySenderMs, worstFrameMs: sorted.worstFrameMs, maxRowElements: sorted.maxRowElements },
  }, null, 2));
} finally {
  await app.close();
}
