// The meeting-invite banner in the real app on mock data (task 7.7; the rules
// are 7.4's). The demo mail "Meeting moved to Thursday" carries an invite for
// "Team standup". Steps:
//   1. the banner shows GNOME's words: the title, a when line with its time
//      zone, the place, and Accept / Tentative / Decline with their tooltips;
//   2. Accept: the buttons wait; then the toast "Response sent to Alex", the
//      line "You accepted · reply sent" with Change in place of the buttons,
//      a reply in Sent ("Accepted: Team standup"), and the invitation file in
//      the recording opener's log (GNOME opens it on Accept too);
//   3. Change brings the three buttons back, the last answer marked;
//   4. Decline sends a second reply and shows its line; the file is not opened
//      again; nothing reached the network.
// What it cannot see: the mock's own record of the send (METHOD:REPLY,
// PARTSTAT and the recipient) is asserted in Rust state tests; here only what
// the screen and the opener show. The invite text is drawn as text: no frame,
// image or script in the banner.
// Run with ALCEDO_MOCK=1 e2e/headless.sh e2e/run-e2e.sh invites.mjs
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, counterLog] = process.argv.slice(2);
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir || !process.env.E2E_OPENED_LOG) throw new Error('run through run-e2e.sh: its folders are not set');
const SUBJECT = 'Meeting moved to Thursday';
const opened = () => readFileSync(process.env.E2E_OPENED_LOG, 'utf8').split('\n').filter(Boolean);
const requests = () => readFileSync(counterLog, 'utf8').split('\n').filter(Boolean);

// The mock run's layout, with a short send delay so a reply goes within the run.
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({
    reading_pane: 'bottom',
    folder_pane_accounts: 'stacked',
    window_width: 1600,
    window_height: 900,
    message_list_mode: 'flat',
    send_delay_seconds: 2,
  }),
);

const app = await openApp(application);
const failures = [];
const check = (what, ok, detail) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};
const value = (script) => app.run(`return ${script}`);
const text = (selector) => value(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`);
const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((toast) => toast.textContent)`);
const buttons = () => value(`[...document.querySelectorAll('.invite-banner button')].map((b) => b.textContent.trim())`);
const titles = () => value(`[...document.querySelectorAll('.invite-banner button')].map((b) => b.title)`);
const clickInvite = async (label) =>
  app.click(await app.find('xpath', `//*[contains(@class,'invite-banner')]//button[normalize-space()='${label}']`));

/** The invite is on one of the three same-named mails: try each row until the banner shows. */
async function openInviteMail() {
  // The list draws only the rows in view, and the demo's HTML samples push the invite
  // mails below it: each try that finds none scrolls the list on by half a page.
  const count = await waitUntil('rows of the invite mail', () =>
    value(`(() => {
      const found = [...document.querySelectorAll('.row:not(.placeholder)')].filter((r) => r.querySelector('.subject-line')?.textContent.includes(${JSON.stringify(SUBJECT)})).length;
      const list = document.querySelector('.list-scroll');
      if (!found && list) {
        const end = list.scrollHeight - list.clientHeight;
        list.scrollTop = list.scrollTop >= end ? 0 : Math.min(end, list.scrollTop + list.clientHeight / 2);
      }
      return found;
    })()`),
  );
  for (let nth = 0; nth < count; nth += 1) {
    const index = await value(`(() => {
      const rows = [...document.querySelectorAll('.row:not(.placeholder)')].filter((r) => r.querySelector('.subject-line')?.textContent.includes(${JSON.stringify(SUBJECT)}));
      rows[${nth}].scrollIntoView({ block: 'center' });
      return rows[${nth}].getAttribute('aria-rowindex');
    })()`);
    await app.click(await app.find('css selector', `.row[aria-rowindex="${index}"]`));
    await waitUntil('the mail', async () => (await text('.reader-subject')) === SUBJECT);
    const shown = await waitUntil('the banner', () => value(`Boolean(document.querySelector('.invite-banner .invite-title'))`), 4_000).catch(() => false);
    if (shown) return true;
  }
  return false;
}

try {
  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  const shown = await openInviteMail();
  check('the invite mail has a banner', shown, await text('.reader-subject'));
  await waitUntil('the file to be read', async () => (await text('.invite-title')) === 'Team standup');

  // 1. GNOME's words.
  const when = await text('.invite-line');
  const place = await value(`[...document.querySelectorAll('.invite-line')].map((l) => l.textContent)`);
  console.log(JSON.stringify({ when, place, buttons: await buttons() }));
  check('the title is the event', (await text('.invite-title')) === 'Team standup', await text('.invite-title'));
  check('the when line has a time and a zone', /\d{1,2}:\d{2}.*\b[A-Z]{2,5}\b/.test(when), when);
  check('the place shows', place.includes('Conference Room B'), place);
  check('the three replies', JSON.stringify(await buttons()) === '["Accept","Tentative","Decline"]', await buttons());
  check('GNOME tooltips', (await titles())[2] === "Reply that you won't attend", await titles());
  check(
    'the banner is text only',
    await value(`document.querySelectorAll('.invite-banner iframe, .invite-banner img, .invite-banner script').length === 0`),
    'found an element',
  );

  // 2. Accept.
  await clickInvite('Accept');
  const sentToast = await waitUntil(
    'the sent toast',
    async () => (await toasts()).find((line) => line.startsWith('Response sent to')) ?? '',
    30_000,
  );
  check('the toast names the organiser', sentToast === 'Response sent to Alex', sentToast);
  const answered = await waitUntil('the answered line', async () => (await text('.invite-answered')) || '');
  check('the answered line', answered === 'You accepted · reply sent', answered);
  check('only Change is left', JSON.stringify(await buttons()) === '["Change"]', await buttons());
  await pause(1500);
  const files = opened();
  console.log(JSON.stringify({ opened: files }));
  check('the invitation file was opened, once', files.length === 1 && files[0].endsWith('.ics'), files);

  // The reply is in Sent.
  await app.click(await app.find('css selector', '.account[aria-label="Alice Gmail"] .folder-button.kind-sent'));
  const sentRow = await waitUntil('the reply in Sent', async () =>
    (await value(`[...document.querySelectorAll('.row:not(.placeholder) .subject-line')].map((r) => r.textContent)`)).find((s) =>
      s.startsWith('Accepted:'),
    ),
  );
  check('the reply is in Sent', sentRow.includes('Team standup'), sentRow);
  await app.click(await app.find('css selector', '.account[aria-label="Alice Gmail"] .folder-button.kind-inbox'));

  // 3. Change, then Decline.
  check('the invite mail opens again', await openInviteMail(), 'no banner');
  await clickInvite('Change');
  await waitUntil('the buttons back', async () => (await buttons()).includes('Decline'));
  const current = await value(`[...document.querySelectorAll('.invite-reply.current')].map((b) => b.textContent.trim())`);
  check('the last answer is marked', JSON.stringify(current) === '["Accept"]', current);
  await clickInvite('Decline');
  const declined = await waitUntil('the declined line', async () => {
    const line = await text('.invite-answered');
    return line.startsWith('You declined') ? line : '';
  }, 30_000);
  check('the declined line', declined === "You declined · reply sent", declined);
  await pause(1000);
  check('Decline opened nothing more', opened().length === 1, opened());
  check('nothing reached the network', requests().length === 0, requests());
  check('no other window', (await app.windows()).length === 1, await app.windows());
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: invite banner words; Accept, Change and Decline reach only the mock; Accept opens the .ics in the recording opener');
