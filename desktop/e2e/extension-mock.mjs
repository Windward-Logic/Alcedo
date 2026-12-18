// The extension's button on the sent toast (task B3.7). It needs a send that
// succeeds, which the seeded accounts cannot do, so this runs the test binary on
// mock data:
//   APP=<target>/debug/alcedo-desktop-test-ext \
//     ALCEDO_MOCK=1 e2e/headless.sh e2e/run-e2e.sh extension-mock.mjs
//
// 1. Write a message and send it: "Message sent" offers "Echo sent".
// 2. Pressing it shows the extension's toast, which says no thread came with a
//    new message; the same on a reply says one did (the sent toast's thread).
// 3. Ctrl+Shift+R does not reload the page (WebKitGTK), in a field of the main
//    window and in the composer.
// 4. The composer tool's keys (Ctrl+Shift+E) open the echo panel from the
//    composer's Subject field and from inside the HTML editor frame; Escape in
//    the panel's own field does not discard the message.
// 5. With the echo space shown over that composer, Delete (the composer's
//    Discard) does nothing, and Ctrl+N (Compose) still works: it leaves the
//    space for the mail.
// 6. (Run first.) "Add to Calendar" offered to extensions (B7.1), on the mock's
//    invite "Meeting moved to Thursday" (a request the account may answer, so
//    Accept and Tentative add the meeting, as in GNOME). With echo not taking
//    it, Accept opens the invitation file as before (the recording opener's log
//    has it once). With "Echo takes invites" switched on in the Echo page,
//    Tentative is taken by echo (its toast names the meeting, with no file, as
//    GNOME offers none on a reply) and nothing more is opened.
import { readFileSync } from 'node:fs';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
if (process.env.ALCEDO_MOCK !== '1') throw new Error('extension-mock.mjs needs ALCEDO_MOCK=1: it sends a message');
if (!process.env.E2E_OPENED_LOG) throw new Error('run through run-e2e.sh: the opener log is not set');
const INVITE_SUBJECT = 'Meeting moved to Thursday';
const opened = () => readFileSync(process.env.E2E_OPENED_LOG, 'utf8').split('\n').filter(Boolean);

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  const element = (selector) => app.find('css selector', selector);
  const toasts = () => value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent)`);

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);

  // 6. "Add to Calendar" through Accept and Tentative, first.
  const text = (selector) => value(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`);
  const inviteButtons = () => value(`[...document.querySelectorAll('.invite-banner button')].map((b) => b.textContent.trim())`);
  const clickInvite = async (label) =>
    app.click(await app.find('xpath', `//*[contains(@class,'invite-banner')]//button[normalize-space()='${label}']`));
  const closeToasts = async () => {
    await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
    await waitUntil('the toasts to be closed', async () => (await toasts()).length === 0);
  };
  // The invite is on one of the same-named mails (as invites.mjs finds it): each try that
  // finds none in view scrolls the list on.
  const rowsOfInvite = `[...document.querySelectorAll('.row:not(.placeholder)')].filter((r) => r.querySelector('.subject-line')?.textContent.includes(${JSON.stringify(INVITE_SUBJECT)}))`;
  const inviteCount = await waitUntil('rows of the invite mail', () =>
    value(`(() => {
      const found = ${rowsOfInvite}.length;
      const list = document.querySelector('.list-scroll');
      if (!found && list) {
        const end = list.scrollHeight - list.clientHeight;
        list.scrollTop = list.scrollTop >= end ? 0 : Math.min(end, list.scrollTop + list.clientHeight / 2);
      }
      return found;
    })()`),
  );
  let hasBanner = false;
  for (let nth = 0; nth < inviteCount && !hasBanner; nth += 1) {
    const index = await value(`(() => { const row = ${rowsOfInvite}[${nth}]; row.scrollIntoView({ block: 'center' }); return row.getAttribute('aria-rowindex'); })()`);
    await app.click(await element(`.row[aria-rowindex="${index}"]`));
    await waitUntil('the invite mail', async () => (await text('.reader-subject')) === INVITE_SUBJECT);
    hasBanner = await waitUntil('the banner', () => value(`Boolean(document.querySelector('.invite-banner .invite-title'))`), 4_000).catch(() => false);
  }
  if (!hasBanner) throw new Error('no invite mail has a banner');
  await waitUntil('the invite to be read', async () => (await text('.invite-title')) === 'Team standup');
  await clickInvite('Accept');
  await waitUntil('the answered line', async () => (await text('.invite-answered')) === 'You accepted · reply sent', 60_000);
  await pause(1500);
  const afterAccept = { opened: opened(), toasts: await toasts() };
  if (afterAccept.opened.length !== 1 || !afterAccept.opened[0].endsWith('.ics')) throw new Error(`Accept with echo not taking: ${JSON.stringify(afterAccept)}`);
  if (afterAccept.toasts.some((line) => line.startsWith('Echo took invite'))) throw new Error(`echo took the invite with its switch off: ${JSON.stringify(afterAccept)}`);
  console.log(`extension-mock: Accept with echo not taking the invite opened the file once ${JSON.stringify(afterAccept)}`);
  await closeToasts();

  // Echo's switch, on its Preferences page.
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await waitUntil('Preferences in the main menu', () => app.find('xpath', menuItem('Preferences')).catch(() => null)));
  await waitUntil('the Preferences window', () => value(`Boolean(document.querySelector('.prefs-dialog'))`));
  await app.run(`[...document.querySelectorAll('.prefs-tabs button')].find((b) => b.textContent === 'Echo')?.click(); return 1`);
  await waitUntil('the Echo page', () => value(`Boolean(document.querySelector('.extension-page[data-extension="echo"] .echo-take-invites'))`));
  await app.run(`document.querySelector('.echo-take-invites').click(); return 1`);
  await waitUntil('"Echo takes invites" on', () => value(`document.querySelector('.echo-take-invites')?.checked === true`));
  await app.click(await element('.prefs-dialog .round-close'));
  await waitUntil('Preferences to close', async () => !(await value(`Boolean(document.querySelector('.prefs-dialog'))`)));

  await clickInvite('Change');
  await waitUntil('the replies back', async () => (await inviteButtons()).includes('Tentative'));
  await clickInvite('Tentative');
  const taken = await waitUntil('echo to take the invite', async () => (await toasts()).find((line) => line.startsWith('Echo took invite')) ?? null, 30_000);
  if (taken !== 'Echo took invite: Team standup (no file)') throw new Error(`echo's toast: ${taken}`);
  await waitUntil('the tentative line', async () => (await text('.invite-answered')) === 'You replied tentative · reply sent', 60_000);
  await pause(1500);
  if (opened().length !== 1) throw new Error(`a file opened though echo took the invite: ${JSON.stringify(opened())}`);
  console.log(`extension-mock: Tentative with "Echo takes invites" on: toast ${JSON.stringify(taken)}, nothing more opened ${JSON.stringify(opened())}`);
  await closeToasts();

  await app.click(await element('.rail-button[aria-label="Compose"]'));
  const to = await waitUntil('the composer', () => element('.composer input[aria-label="To"]').catch(() => null));
  await app.type(to, 'bob@example.com');
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), 'Echo sent check');
  await app.type(await element('textarea[aria-label="Message body"]'), 'See you');
  await app.click(await element('.composer-send'));

  // The send delay runs first.
  const button = `[...document.querySelectorAll('.toast')]
    .filter((t) => t.querySelector('.toast-text').textContent.startsWith('Message sent'))
    .flatMap((t) => [...t.querySelectorAll('.toast-button')])
    .find((b) => b.textContent === 'Echo sent')`;
  await waitUntil('"Echo sent" on the sent toast', () => value(`Boolean(${button})`), 60_000);
  console.log(`extension-mock: the sent toast offers "Echo sent": ${JSON.stringify(await toasts())}`);
  await app.run(`${button}.click(); return 1`);
  await waitUntil('the extension toast', async () => (await toasts()).includes('Echo sent ran: no thread'));
  console.log('extension-mock: "Echo sent" ran the extension, toast "Echo sent ran: no thread"');

  // A reply is filed under the thread of the mail it answers.
  await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
  await waitUntil('the toasts to be closed', async () => (await toasts()).length === 0);
  await app.click(await element('.message-list .row:not(.placeholder)'));
  await app.click(await waitUntil('the Reply button', () => app.find('xpath', `//div[@role='toolbar']//button[normalize-space()='Reply']`).catch(() => null)));
  await waitUntil('the reply composer', () => element('.composer .composer-send').catch(() => null));
  await app.click(await element('.composer-send'));
  await waitUntil('"Echo sent" on the reply\'s sent toast', () => value(`Boolean(${button})`), 60_000);
  await app.run(`${button}.click(); return 1`);
  await waitUntil('the extension toast for the reply', async () => (await toasts()).includes('Echo sent ran: thread'));
  console.log('extension-mock: "Echo sent" on a reply ran the extension, toast "Echo sent ran: thread"');
  // The toasts would cover the composer's buttons below.
  await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
  await waitUntil('the toasts to be closed', async () => (await toasts()).length === 0);

  const chord = (keys) =>
    app.request('POST', '/actions', {
      actions: [
        {
          type: 'key',
          id: 'keyboard',
          actions: [...keys.map((key) => ({ type: 'keyDown', value: key })), ...keys.reverse().map((key) => ({ type: 'keyUp', value: key }))],
        },
      ],
    });
  const CONTROL = '\uE009';
  const SHIFT = '\uE008';
  const ESCAPE = '\uE00C';
  // A page that reloads loses this.
  await app.run(`window.__echoMarker = 'kept'; return 1`);
  const marker = () => value(`window.__echoMarker ?? 'reloaded'`);

  // 3. Ctrl+Shift+R in a field of the main window.
  await app.click(await element('.search-field input'));
  await chord([CONTROL, SHIFT, 'r']);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  if ((await marker()) !== 'kept') throw new Error('Ctrl+Shift+R reloaded the page');
  // So the composer below is the one Compose opens.
  if (await value(`Boolean(document.querySelector('.composer'))`)) throw new Error('Ctrl+Shift+R in the search field opened a composer');
  console.log('extension-mock: Ctrl+Shift+R in the search field did not reload the page');

  // 4. The tool's keys in the composer's Subject field.
  await app.click(await element('.rail-button[aria-label="Compose"]'));
  const subject = await waitUntil('a new composer', () =>
    app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`).catch(() => null),
  );
  await app.click(subject);
  await chord([CONTROL, SHIFT, 'r']);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  if ((await marker()) !== 'kept') throw new Error('Ctrl+Shift+R in the composer reloaded the page');
  if (await value(`Boolean(document.querySelector('.echo-tool'))`)) throw new Error('Ctrl+Shift+R ran the echo tool');
  console.log('extension-mock: Ctrl+Shift+R in the composer did not reload the page or run the tool');
  await chord([CONTROL, SHIFT, 'e']);
  const panel = await waitUntil('the echo panel from Subject', async () => (await value(`document.querySelector('.echo-tool-length')?.textContent ?? ''`)) || null);
  console.log(`extension-mock: Ctrl+Shift+E in Subject opened the echo panel: "${panel}"`);

  // Escape in the panel's own field leaves the message alone.
  await app.click(await element('.echo-tool-note'));
  await chord([ESCAPE]);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  if (await value(`Boolean(document.querySelector('.dialog'))`)) throw new Error('Escape in the echo panel asked to discard');
  if (!(await value(`Boolean(document.querySelector('.composer'))`))) throw new Error('Escape in the echo panel closed the composer');
  console.log('extension-mock: Escape in the echo panel did not discard the message');
  await app.click(await element('.echo-tool-close'));

  // The same keys inside the HTML editor frame.
  await app.run(`const box = document.querySelector('.composer-format select');
    box.value = 'html';
    box.dispatchEvent(new Event('change', { bubbles: true })); return 1`);
  const frame = await waitUntil('the editor frame', () => element('iframe.editor-frame').catch(() => null), 15_000);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await app.run(`document.querySelector('iframe.editor-frame').scrollIntoView({ block: 'center' }); return 1`);
  await app.frame(frame);
  // The caret on the empty first line, as formats.mjs places it.
  await app.run(`const box = document.getElementById('editor');
    box.focus();
    const range = document.createRange();
    range.selectNodeContents(box.firstElementChild ?? box);
    range.collapse(true);
    getSelection().removeAllRanges();
    getSelection().addRange(range); return 1`);
  await app.click(await element('#editor'));
  await chord([CONTROL, SHIFT, 'e']);
  await app.topFrame();
  const framePanel = await waitUntil('the echo panel from the editor frame', async () => (await value(`document.querySelector('.echo-tool-length')?.textContent ?? ''`)) || null);
  console.log(`extension-mock: Ctrl+Shift+E in the HTML editor opened the echo panel: "${framePanel}"`);
  if ((await marker()) !== 'kept') throw new Error('the page reloaded');

  // 5. Keys while the echo space is shown.
  await app.click(await element('nav.rail .rail-button[aria-label="Echo space"]'));
  await waitUntil('the echo space', () => value(`Boolean(document.querySelector('main.extension-space .echo-space'))`));
  const DELETE = '\uE017';
  await chord([DELETE]);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  if (await value(`Boolean(document.querySelector('.dialog'))`)) throw new Error('Delete in the echo space asked to discard the message');
  if (!(await value(`Boolean(document.querySelector('.composer'))`))) throw new Error('Delete in the echo space discarded the message');
  if (!(await value(`Boolean(document.querySelector('main.extension-space'))`))) throw new Error('Delete left the echo space');
  console.log('extension-mock: Delete in the echo space did nothing');
  await chord([CONTROL, 'n']);
  await waitUntil('Ctrl+N to leave the echo space for the mail', async () =>
    !(await value(`Boolean(document.querySelector('main.extension-space'))`)) &&
    (await value(`document.querySelector('main.content:not(.extension-space):not(.contacts-pane)')?.offsetParent != null`)),
  );
  console.log('extension-mock: Ctrl+N in the echo space left it for the mail');
} finally {
  await app.close();
}
console.log('extension-mock: ok');
