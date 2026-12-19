// New-mail notifications on the fake notification server (tasks 6.5a and
// 6.5b), with the demo app in the background: the demo delivers a contact's
// mail, a code mail, a blocked sender's mail and three more of the contact's;
// the fake records each Notify (title, body, buttons; nothing for the blocked
// one). Then clicks the server sends: a spoof from another program, an id and
// a key not of this run, Mark as read, Delete (with an activation token),
// Copy (the clipboard log), a notification the server closed, and last the
// banner with the server's close right behind it, which opens the message.
// The screen is checked after each.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh notifications.mjs.
import { execFile } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { desktopBusRecords, fakeDesktop, gv, openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const run = promisify(execFile);
const expect = (what, actual, wanted) => {
  if (JSON.stringify(actual) !== JSON.stringify(wanted)) {
    throw new Error(`${what}: ${JSON.stringify(actual)}, not ${JSON.stringify(wanted)}`);
  }
};
const LUNCH = 'Lunch on Friday?';
const CODE_SUBJECT = 'Your sign-in code';
const SALE = 'Today only: 70% off everything';

const notifies = () => desktopBusRecords('notify');
const closedIds = () => desktopBusRecords('close-notification').map((record) => record.id);
/** What the app has copied, one JSON string a line. */
const copied = () =>
  existsSync(process.env.ALCEDO_E2E_CLIPBOARD_LOG)
    ? readFileSync(process.env.ALCEDO_E2E_CLIPBOARD_LOG, 'utf8')
        .split('\n')
        .filter((line) => line !== '')
        .map((line) => JSON.parse(line))
    : [];

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  /** Rows with `subject`, and how many of them are unread. */
  const rows = (subject) =>
    value(`(() => {
      const rows = [...document.querySelectorAll('.row:not(.placeholder)')]
        .filter((row) => row.querySelector('.subject-line')?.textContent === ${JSON.stringify(subject)});
      return { all: rows.length, unread: rows.filter((row) => row.classList.contains('unread')).length };
    })()`);
  const rowsAre = (subject, wanted) =>
    waitUntil(`${subject} rows ${JSON.stringify(wanted)}`, async () => JSON.stringify(await rows(subject)) === JSON.stringify(wanted), 15_000);
  const deliver = async (name) => {
    const ask = join(process.env.ALCEDO_E2E_DELIVER, name);
    writeFileSync(ask, '');
    await waitUntil(`the delivery ${name} to be taken`, () => !existsSync(ask));
  };
  /** The next Notify record, and that no other came with it. */
  const nextNotify = async (count) => {
    await waitUntil(`notification ${count}`, () => notifies().length >= count, 15_000);
    await pause(500);
    expect('notifications so far', notifies().length, count);
    return notifies()[count - 1];
  };
  const appAlive = async () => {
    const { stdout } = await run('pgrep', ['-f', application]).catch(() => ({ stdout: '' }));
    if (!stdout.trim()) throw new Error('the app is gone');
  };

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);
  // In the headless shell no window has the keyboard: the main window is in
  // the background, as the rule needs.
  expect('window focus', await value('document.hasFocus()'), false);
  expect('notifications at start', notifies().length, 0);

  // A contact's mail: one notification (the Inbox as it was is no new mail).
  await deliver('1-contact');
  await rowsAre(LUNCH, { all: 1, unread: 1 });
  const contact = await nextNotify(1);
  expect('title', contact.summary, 'Carol');
  expect('body', contact.body, LUNCH);
  expect('buttons', contact.actions, ['default', '', 'mark-read', 'Mark as read', 'delete', 'Delete']);
  expect('urgency', contact.urgency, 1);
  expect('desktop entry', contact.desktop_entry, 'email.alcedo.Desktop');
  expect('app', contact.app, 'Alcedo');

  // A code mail: the code, and Copy.
  await deliver('2-code');
  await rowsAre(CODE_SUBJECT, { all: 1, unread: 1 });
  const code = await nextNotify(2);
  expect('code title', code.summary, 'Example Bank');
  if (!/^Verification code\n482\s?913$/.test(code.body)) throw new Error(`code body ${JSON.stringify(code.body)}`);
  expect('code buttons', code.actions, ['default', '', 'copy', 'Copy', 'mark-read', 'Mark as read', 'delete', 'Delete']);

  // A blocked sender's mail: in the list, and no notification.
  await deliver('3-blocked');
  await rowsAre(SALE, { all: 1, unread: 1 });
  await pause(1000);
  expect('notifications after the blocked sender', notifies().length, 2);

  // Three more of Carol's, for Mark as read, Delete and the server's close.
  for (const [index, name] of ['4-contact', '5-contact', '6-contact'].entries()) {
    await deliver(name);
    await rowsAre(LUNCH, { all: index + 2, unread: index + 2 });
    await nextNotify(3 + index);
  }
  const [first, codeId, markRead, deleted, dismissed] = [1, 2, 3, 4, 5].map((n) => notifies()[n - 1].id);
  expect('nothing closed yet', closedIds(), []);

  // Clicks that are not the server's, or not of this run, do nothing.
  await run('gdbus', [
    'emit', '--session', '--object-path', '/org/freedesktop/Notifications',
    '--signal', 'org.freedesktop.Notifications.ActionInvoked', gv.u(deleted), gv.s('delete'),
  ], { timeout: 10_000 });
  await fakeDesktop('InvokeAction', gv.u(999), gv.s('delete'));
  await fakeDesktop('InvokeAction', gv.u(deleted), gv.s('reply'));
  await pause(1500);
  expect('closed after foreign clicks', closedIds(), []);
  await rowsAre(LUNCH, { all: 4, unread: 4 });

  // Mark as read: the row is read, the notification comes down.
  await fakeDesktop('InvokeAction', gv.u(markRead), gv.s('mark-read'));
  await waitUntil('Mark as read to close its notification', () => closedIds().includes(markRead));
  await rowsAre(LUNCH, { all: 4, unread: 3 });

  // Delete, with the token a real server sends first (used up in the
  // background): the row goes to Trash with Undo.
  await fakeDesktop('EmitActivationToken', gv.u(deleted), gv.s('e2e-token-delete'));
  await fakeDesktop('InvokeAction', gv.u(deleted), gv.s('delete'));
  await waitUntil('Delete to close its notification', () => closedIds().includes(deleted));
  await rowsAre(LUNCH, { all: 3, unread: 2 });
  await textIs('.toast-text', 'Moved to Trash.');
  await appAlive();

  // Copy: the code goes to the clipboard, then "Code copied".
  await fakeDesktop('EmitActivationToken', gv.u(codeId), gv.s('e2e-token-copy'));
  await fakeDesktop('InvokeAction', gv.u(codeId), gv.s('copy'));
  await waitUntil('the code on the clipboard', () => copied().includes('482913'));
  expect('copied', copied(), ['482913']);
  await waitUntil('Copy to close its notification', () => closedIds().includes(codeId));
  await waitUntil('"Code copied"', async () =>
    (await value(`[...document.querySelectorAll('.toast-text')].map((e) => e.textContent).join('|')`)).includes('Code copied'),
  );

  // Closed by the server (the person dismissed it): a later click on it is
  // not taken.
  await fakeDesktop('Close', gv.u(dismissed), gv.u(2));
  await pause(500);
  await fakeDesktop('InvokeAction', gv.u(dismissed), gv.s('mark-read'));
  await pause(1500);
  await rowsAre(LUNCH, { all: 3, unread: 2 });
  if (closedIds().includes(dismissed)) throw new Error('the app closed a notification the server had closed');

  // The banner, as a real server sends it: the click, then its own close at
  // once. The window comes forward with the message open, read.
  await fakeDesktop('InvokeAction', gv.u(first), gv.s('default'));
  await fakeDesktop('Close', gv.u(first), gv.u(2));
  await textIs('.reader-subject', LUNCH);
  await rowsAre(LUNCH, { all: 3, unread: 1 });
  expect('notifications in all', notifies().length, 5);
  await appAlive();
} finally {
  await app.close();
}
const output = join(process.env.E2E_DESKTOP_BUS_LOG, '..', 'desktop-bus.out');
expect('the fake desktop bus said', readFileSync(output, 'utf8'), '');
console.log('PASSED: new mail is notified on the fake server, and each click does its own thing');
