// The Phase 6 harness (task 6.2b), with the demo app running: run-e2e.sh's
// fake desktop bus answers inside the sandbox (capabilities, a recorded
// Notify and close, a recorded launcher signal, its control interface and
// its error answer), openApp passes command-line arguments, and the demo's
// delivery hook (ALCEDO_E2E_DELIVER) brings new mail into the list. That the
// fake is gone after the run is run-e2e.sh's own check, on every run.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh desktop-bus.mjs.
import { execFile } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { desktopBusRecords, fakeDesktop, gv, openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const run = promisify(execFile);
const gdbus = async (...args) => (await run('gdbus', args, { timeout: 10_000 })).stdout.trim();
const notifications = (method, ...args) =>
  gdbus(
    'call',
    '--session',
    '--dest',
    'org.freedesktop.Notifications',
    '--object-path',
    '/org/freedesktop/Notifications',
    '--method',
    `org.freedesktop.Notifications.${method}`,
    ...args,
  );
const expect = (what, actual, wanted) => {
  if (actual !== wanted) throw new Error(`${what}: ${JSON.stringify(actual)}, not ${JSON.stringify(wanted)}`);
};

// Inside the sandbox: the bus is the private one.
if (!process.env.DBUS_SESSION_BUS_ADDRESS?.includes(`path=${process.env.ALCEDO_E2E_SANDBOX}/`)) {
  throw new Error('not on the sandbox bus');
}

// The notification server.
expect('capabilities', await notifications('GetCapabilities'), "(['actions', 'body'],)");
const id = await notifications(
  'Notify',
  gv.s('Smoke'),
  gv.u(0),
  gv.s(''),
  gv.s('Summary'),
  gv.s('Body'),
  "['default', '']",
  '{}',
  'int32 -1',
);
const notified = /^\(uint32 (\d+),\)$/.exec(id)?.[1];
if (!notified) throw new Error(`Notify answered ${id}`);
await waitUntil('the Notify record', () => desktopBusRecords('notify').some((r) => r.summary === 'Summary'));
await notifications('CloseNotification', gv.u(notified));
await waitUntil('the close record', () => desktopBusRecords('close-notification').some((r) => r.id === Number(notified)));
for (const name of ['org.freedesktop.Notifications', 'org.kde.StatusNotifierWatcher', 'dev.alcedo.E2E.FakeDesktop']) {
  if (!desktopBusRecords('owned').some((r) => r.name === name)) throw new Error(`${name} is not the fake's`);
}

// The launcher signal the badge sends.
await gdbus(
  'emit',
  '--session',
  '--object-path',
  '/com/canonical/unity/launcherentry/smoke',
  '--signal',
  'com.canonical.Unity.LauncherEntry.Update',
  gv.s('application://smoke.desktop'),
  "{'count': <int64 3>, 'count-visible': <true>}",
);
await waitUntil('the launcher record', () =>
  desktopBusRecords('launcher').some((r) => r.uri === 'application://smoke.desktop' && r.props.count === 3),
);

// The control interface: an emit, the tray list, and an error answer for an
// item that is not there.
expect('InvokeAction', await fakeDesktop('InvokeAction', gv.u(1), gv.s('default')), '()');
expect('Items', await fakeDesktop('Items'), '(@as [],)');
const refused = await fakeDesktop('MenuLabels', gv.s(':1.9999'), gv.s('/MenuBar')).then(
  () => null,
  (error) => String(error),
);
if (!refused?.includes('dev.alcedo.E2E.Failed')) throw new Error(`MenuLabels on no item: ${refused}`);

// The app, started with an argument, beside the fake; then the delivery hook.
const app = await openApp(application, ['e2e-smoke']);
try {
  const value = (script) => app.run(`return ${script}`);
  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);
  const { stdout } = await run('pgrep', ['-f', `${application} e2e-smoke`]);
  if (!stdout.trim()) throw new Error('the app did not get its argument');

  const lunch = () => value(`[...document.querySelectorAll('.message-list .subject-line')].some((e) => e.textContent.includes('Lunch on Friday?'))`);
  if (await lunch()) throw new Error('the delivered mail is there before the delivery');
  const ask = join(process.env.ALCEDO_E2E_DELIVER, '1-contact');
  writeFileSync(ask, '');
  await waitUntil('the delivery file to be taken', () => !existsSync(ask));
  await waitUntil('the delivered mail in the list', lunch, 15_000);
  // Nothing in the app shows notifications yet (6.5b): the demo sent none.
  expect('notifications from the app', desktopBusRecords('notify').filter((r) => r.app !== 'Smoke').length, 0);
} finally {
  await app.close();
}
// The fake's own output is clean.
const output = join(process.env.E2E_DESKTOP_BUS_LOG, '..', 'desktop-bus.out');
expect('the fake desktop bus said', readFileSync(output, 'utf8'), '');
console.log('PASSED: the fake desktop bus answers inside the sandbox, and the demo delivers on request');
