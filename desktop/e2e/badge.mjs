// The unread badge and attention (task 6.4) in the real app, on mock data
// (ALCEDO_MOCK=1 ... run-e2e.sh badge.mjs). The app's real launcher signal
// goes to run-e2e.sh's fake desktop bus, which records each Unity
// `LauncherEntry` `Update`; nothing signs in and nothing is sent.
//
// The app sends the same count under two launcher names (GNOME does too), so
// only the `application://email.alcedo.Desktop.desktop` records are read, and
// the bare name is checked to agree.
//
// 1. At start the count is the Inbox unread of every account, shown and not
//    urgent (the start-up counts are no news).
// 2. Opening an unread message marks it read: the count falls by one.
// 3. The demo delivers a contact's mail while the window has no keyboard
//    focus (the headless shell never tells the window it has any): the count
//    rises by one and the badge asks for attention.
// 4. Reading that mail takes the request back (GNOME's rule: a count that
//    changes without rising is a plain update) and the count falls.
//
// Not here: the window gaining the keyboard clears the request. The headless
// shell sends the app no focus event at all (checked with a temporary log line,
// not kept), so that half is a state test (`focus_clears_attention`) and a
// by-hand step.
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { desktopBusRecords, openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const deliverDir = process.env.ALCEDO_E2E_DELIVER;
if (!deliverDir) throw new Error('run through run-e2e.sh inside e2e/headless.sh');

const failures = [];
const expect = (what, got, wanted) => {
  if (JSON.stringify(got) !== JSON.stringify(wanted)) failures.push(`${what}: ${JSON.stringify(got)}, wanted ${JSON.stringify(wanted)}`);
};

const NAMES = ['application://email.alcedo.Desktop.desktop', 'application://email.alcedo.Desktop'];
/** What the badge was told, in order: [count, visible, urgent] under `uri`. */
const told = (uri = NAMES[0]) =>
  desktopBusRecords('launcher')
    .filter((record) => record.uri === uri)
    .map(({ props }) => [props.count, props['count-visible'], props.urgent]);
const last = () => told().at(-1);
const settled = async () => {
  // The start-up counts and the first mail's mark-read answer come one after
  // another; wait until nothing new arrives for a while.
  let seen = -1;
  for (;;) {
    await new Promise((resolve) => setTimeout(resolve, 1500));
    if (told().length === seen) return last();
    seen = told().length;
  }
};

/** Deliver one demo mail (`name` is `contact`, `code` or `blocked`) and wait until the app took it. */
async function deliver(name, number) {
  const file = join(deliverDir, `${number}-${name}`);
  writeFileSync(file, '');
  await waitUntil('the delivery file to be taken', () => !existsSync(file));
}

const app = await openApp(application);
try {
  const value = (expression) => app.run(`return ${expression}`);
  await waitUntil(
    'the folder pane',
    async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0,
    30_000,
  );

  // 1.
  const start = await settled();
  console.log(`count at start: ${start[0]}`);
  if (!(start[0] > 0)) failures.push(`no count at start: ${JSON.stringify(start)}`);
  expect('shown and not urgent at start', [start[1], start[2]], [true, false]);
  expect('the start-up counts ask for no attention', told().filter(([, , urgent]) => urgent), []);
  expect('both launcher names agree', told(NAMES[1]), told());

  // 2. Opening an unread message marks it read.
  await app.click(await app.find('css selector', '.row.unread:not(.placeholder)'));
  await waitUntil('the count to fall by one', () => last()[0] === start[0] - 1);
  expect('after reading, not urgent', last().slice(1), [true, false]);

  // 3. New mail while the window has no keyboard.
  const base = last()[0];
  await deliver('contact', 1);
  await waitUntil('the count to rise by one', () => last()[0] === base + 1);
  expect('new mail in the background asks for attention', last().slice(1), [true, true]);
  expect('both launcher names agree after the mail', told(NAMES[1]), told());

  // 4. Reading it: the request goes, the count falls.
  await app.click(await app.find('css selector', '.row.unread:not(.placeholder)'));
  await waitUntil('the count to fall again', () => last()[0] === base);
  expect('after reading the new mail, not urgent', last().slice(1), [true, false]);
} finally {
  await app.close();
}

if (failures.length) {
  console.error(`FAILED:\n- ${failures.join('\n- ')}`);
  process.exit(1);
}
console.log('PASSED: the dock count follows reading and new mail, and attention is asked for only by new mail in the background');
