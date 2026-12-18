// The extension seam in the real app, with the public test extension (task B1.6).
// Run only through seeded.sh, against the test binary, so the REAL engine runs on
// the seeded demo database (every server refused at once):
//   APP=<target>/debug/alcedo-desktop-test-ext \
//     e2e/seeded.sh e2e/headless.sh e2e/run-e2e.sh extension.mjs
//
// 1. The seeded accounts are shown offline: the banner names all three.
// 2. Preferences has an "Echo" page; its Ping button goes page -> Rust rules ->
//    engine extension -> event -> rules -> page, and "Pong 1" appears (then "Pong 2").
// 3. The sidebar's "Echo" row opens a list of the seeded Inbox's first three messages
//    (filled by the engine extension).
// 4. The row menu of a message offers "Echo", and running it shows the extension's toast.
// 5. The "Echo searches" section: its header folds and unfolds it, and dragging "Echo
//    unread" onto "Echo starred" swaps the rows (synthetic drag events, as in move.mjs).
// 6. "Echo starred" puts is:starred in the search field and lists starred seeded mail.
// 7. Its row menu offers "Echo menu", which shows a toast.
// 8. A search for "lunch" shows the Save button; "Save as echo…" opens the extension's
//    overlay with the query.
// 9. A message opened in the "Echo" list has the extension's reader bar, whose button
//    shows a toast; one opened elsewhere has none.
// 10. General has the "Echo group" switch; its state is Rust's, so it is still on when
//    Preferences is opened again.
// 11. With Grouping set to "Conversations", the Echo list (which the extension sends
//    flat) still shows its three messages as three rows.
// And, between 9's two halves:
// 12. The reader bar's "Echo notify" reaches the desktop's notification server
//     (run-e2e.sh's fake bus); clicking the notification later opens its message.
// 13. "Echo when…" asks for a date and time: a preset answers it, the toast has
//     Undo, and Undo runs the extension's undo.
// 14. The same with a typed date and time, after one the extension refuses.
// 15. A double click on a row of the Echo list opens the extension's draft.
// 16. Delete in the Echo list goes to the extension, not to Trash.
// 17. Outside the Echo list the row menu shows "Echo" disabled, and Delete
//     Permanently enabled (inside the list, which handles Delete, it is disabled).
// 18. The Send button's menu offers "Echo later…": after a preset, the composer
//     closes and the message goes to the extension, which only toasts its subject;
//     nothing is sent (an offline send here would fail at once).
// 19. The composer's "Echo tool" button, in an HTML message in the main window and
//     again once it is in a window of its own: the echo panel opens there with the
//     body's length, and its "Echo upper" puts back the body upper-cased with a
//     script and an onclick handler, which reach the editor made safe.
// 20. The Echo page's "Echo host" goes page -> rules -> host side -> rules, and the
//     rules' toast "Echo host replied" shows (the host reply path).
// 21. The Composing tab has the "Echo composing group", and General does not.
// 22. The main menu has "Echo guide" right after "Help"; it runs through the rules to
//     the host side, whose toast holds the length of the guide's text.
// 23. "Echo later…" on a message with no subject: the question "Send Without a
//     Subject?" is declined with Keep Editing, so the extension is told the send
//     was cancelled and shows "Echo later cancelled"; the message stays open.
// 24. The rail has an "Echo space" button after Contacts. It shows the echo space in
//     place of the mail (folders and list hidden, the keyboard inside the space), the
//     button pressed and Mail not; the space's button toasts "Echo space shown"; the
//     rail's Mail brings the mail back; the palette's (Ctrl+K) "Show Echo space" shows it again,
//     and its rules were told each time (shown 2, left 1).
// 25. The echo space shows a document of the extension's in a frame (SDK ExtensionFrame, served at
//     /ext/echo/hostile?k=): all ten hostile cases of the mock mails, plus a script that plants three
//     functions, an alert() and a script link, with no sanitising. Last, because reading inside a frame
//     leaves the list's keys dead. It checks (a) the frame's address and its sandbox flags, (b) the
//     document loaded, with its own style, (c) the run's request counter saw nothing (and does see a
//     connection made on purpose), no dialog opened, nothing navigated, one window, (d) `typeof` of
//     each planted function is "undefined" inside the frame, (e) the plain link opens only through the
//     link rules (the opener's log has it once) and the javascript: link opens nothing.
// 26. (In 2.) The Echo page shows what its rules were told once after start-up
//     (B7.1): the three seeded accounts' own addresses, lower-cased and sorted, and
//     whether the network counts as up; opened by the person, it has no focus.
// 27. (After 24.) The echo space's "Echo settings" makes its rules open Preferences at
//     the Echo page with the focus "echo-focus" (B7.1's `open_extension_page`), which
//     the page's component is handed.
// 28. (After 24.) The echo space's "Echo activity" (B7.2) shows a toast with the extension's own "Show"
//     button, whose press gives the payload back to its rules ("Echo shown: 1"), and writes Activity Log
//     rows: one with a repeat key (written once for two presses), one with an address that holds a password
//     (shown without it).
// 29. (After 20, B8.1.) The Echo page's "Echo pick": the host side asks for a text file with the app's
//     file dialog (answered from ALCEDO_E2E_PICK_DIR on this seeded run: the first file its filter
//     offers, so the .bin before it is skipped) and toasts its size; the file's name and folder reach no
//     element of the page.
// 30. (After 29, B8.1.) "Echo too large" (a request over the app's cap holding pw-PLANTED) and "Echo
//     unreadable" (one its rules refuse) are refused, and the page is told why: "too_large", then
//     "unreadable", and nothing of either request.
// 31. (In 25, B8.1.) The document's file: link opens nothing, and its mailto: link (clicked last: it leaves
//     the space) starts a message to its address that is on screen, the space gone, the opener untouched.
// 32. (After 31, B8.5; last, because the help window stays open and the checks before count one window.)
//     The Echo page opens Help: "Echo help" at the extension's own guide section (#echo-guide, the
//     section and its nav link there), "Echo help topic" at a bundled topic (#rules), "Echo help unknown"
//     (javascript:alert(1)) opens nothing (help stays at #rules, still two windows), and the help
//     page's own nav link to #echo-guide moves it there.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import net from 'node:net';

import { desktopBusRecords, fakeDesktop, gv, openApp, pause, waitUntil } from './webdriver.mjs';

const [application, counterLog] = process.argv.slice(2);
if (process.env.ALCEDO_MOCK) throw new Error('extension.mjs needs the real engine: run it through seeded.sh');

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  const element = (selector) => app.find('css selector', selector);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
  const rows = () => value(`document.querySelectorAll('.message-list .row:not(.placeholder)').length`);

  await waitUntil('the folder pane', async () => (await value(`document.querySelectorAll('.folder-tree .folder-name').length`)) > 0, 30_000);

  // 1. Offline banners: the demo accounts' servers refuse at once.
  const banner = await waitUntil('the offline banner', async () => (await text('.auth-banner-title')) || null, 30_000);
  for (const name of ['Alice Gmail', 'Bob Outlook', 'Carol Yahoo']) {
    if (!banner.includes(name)) throw new Error(`the banner does not name ${name}: ${banner}`);
  }
  if (!banner.includes('offline')) throw new Error(`the banner does not say offline: ${banner}`);

  // 2. The Echo Preferences page and a round trip through the real engine.
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
  await waitUntil('the Preferences window', () => value(`Boolean(document.querySelector('.prefs-dialog'))`));
  // 10. The group under General. The offline toasts may lie over it, so it is clicked
  // from the page.
  const switchIs = (on) =>
    waitUntil(`the Echo switch ${on ? 'on' : 'off'}`, async () =>
      (await value(`document.querySelector('.echo-group .echo-switch')?.checked`)) === on,
    );
  await switchIs(false);
  await app.run(`document.querySelector('.echo-switch').click(); return 1`);
  await switchIs(true);
  const tab = `//*[contains(@class,"prefs-tabs")]//button[.//span[.="Echo"]]`;
  await waitUntil('the Echo tab to be uncovered', () =>
    value(`(() => {
      const target = document.evaluate('${tab}', document, null, 9, null).singleNodeValue;
      if (!target) return false;
      const box = target.getBoundingClientRect();
      const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
      return top === target || target.contains(top);
    })()`),
  );
  await app.click(await byXpath('the Echo tab', tab));
  await waitUntil('the Echo page', () => value(`Boolean(document.querySelector('.extension-page[data-extension="echo"] .echo-ping'))`));
  // 26. What the rules were told of the own addresses and the network.
  const addresses = await waitUntil('the own addresses', async () => (await text('.echo-addresses')) || null);
  if (addresses !== 'Echo addresses: alice@gmail.com, bob@outlook.com, carol@yahoo.com') throw new Error(`the echo page says ${addresses}`);
  const online = await waitUntil('the network state', async () => (await text('.echo-online')) || null);
  if (!/^Echo online: (yes|no)$/.test(online)) throw new Error(`the echo page says ${online}`);
  const ownFocus = await text('.echo-focus');
  if (ownFocus !== 'Echo focus: none') throw new Error(`the page opened by the person has a focus: ${ownFocus}`);
  console.log(`extension: own addresses and network told to the rules: ${JSON.stringify({ addresses, online, focus: ownFocus })}`);
  for (const n of [1, 2]) {
    await app.click(await element('.echo-ping'));
    await waitUntil(`"Pong ${n}"`, async () => (await text('.echo-answer')) === `Pong ${n}`);
  }
  // 20. The host side answers the rules, whose toast shows.
  await app.run(`document.querySelector('.echo-host-ask').click(); return 1`);
  await waitUntil('the host reply toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent === 'Echo host replied')`),
  );
  console.log('extension: host reply, toast "Echo host replied"');
  // 29. A file the host side asks for; the page never learns its name or folder.
  const pickDir = process.env.ALCEDO_E2E_PICK_DIR;
  if (!pickDir) throw new Error('run through run-e2e.sh: the pick folder is not set');
  writeFileSync(join(pickDir, 'a-echo-first.bin'), 'not offered: the filter is text');
  writeFileSync(join(pickDir, 'b-echo-pick.txt'), 'echo picked');
  const pageHolds = (needle) =>
    value(`(() => {
      const needle = ${JSON.stringify(needle)};
      const fields = [...document.querySelectorAll('input, textarea')].map((field) => field.value);
      return document.documentElement.outerHTML.includes(needle) || fields.some((v) => v.includes(needle));
    })()`);
  await app.run(`document.querySelector('.echo-pick').click(); return 1`);
  const picked = await waitUntil('the pick toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent).find((t) => t.startsWith('Echo pick')) ?? null`),
  );
  if (picked !== 'Echo picked 11 bytes') throw new Error(`the pick answered ${picked}`);
  for (const needle of [pickDir, 'b-echo-pick', 'a-echo-first']) {
    if (await pageHolds(needle)) throw new Error(`the page holds the picked file's ${needle === pickDir ? 'folder' : 'name'}`);
  }
  console.log(`extension: file pick, toast ${JSON.stringify(picked)} (the .txt, not the .bin before it); the page holds neither the file's name nor its folder`);
  // 30. Refused requests: the page hears the reason, and nothing of the request.
  await app.run(`document.querySelector('.echo-too-large').click(); return 1`);
  await waitUntil('"too_large"', async () => (await text('.echo-refused')) === 'Echo refused: too_large');
  await app.run(`document.querySelector('.echo-unreadable').click(); return 1`);
  const refusedLine = await waitUntil('"unreadable"', async () =>
    (await text('.echo-refused')) === 'Echo refused: too_large, unreadable' ? text('.echo-refused') : null,
  );
  if (await pageHolds('pw-PLANTED')) throw new Error('the page holds the refused requests\' text');
  console.log(`extension: refused requests, the page shows ${JSON.stringify(refusedLine)} and no text of either`);
  const closePreferences = async () => {
    await app.click(await element('.prefs-dialog .round-close'));
    await waitUntil('Preferences to close', async () => !(await value(`Boolean(document.querySelector('.prefs-dialog'))`)));
  };
  await closePreferences();
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
  await waitUntil('the Preferences window again', () => value(`Boolean(document.querySelector('.prefs-dialog'))`));
  // It may open on the Echo tab, shown last.
  await app.run(`[...document.querySelectorAll('.prefs-tabs button')].find((b) => b.textContent === 'General')?.click(); return 1`);
  await switchIs(true);
  // 21. A group on the Composing tab, and not on General.
  const showTab = (label) =>
    app.run(`[...document.querySelectorAll('.prefs-tabs button')].find((b) => b.textContent === '${label}')?.click(); return 1`);
  const composingGroup = () => text('.prefs-dialog .echo-composing-group .prefs-group-title');
  if (await composingGroup()) throw new Error('the Composing group shows under General');
  await showTab('Composing');
  await waitUntil('the Composing group', async () => (await composingGroup()) === 'Echo composing group');
  if (await value(`Boolean(document.querySelector('.prefs-dialog .echo-group'))`)) throw new Error('the General group shows under Composing');
  console.log(`extension: Composing tab group ${JSON.stringify(await composingGroup())}, none under General`);
  await closePreferences();

  // 22. The main menu's item after Help.
  const menuLabels = () =>
    value(`[...document.querySelectorAll('.menu button[role="menuitem"] .menu-label')].map((l) => l.textContent.trim())`);
  await app.click(await element('button[aria-label="Main Menu"]'));
  const labels = await waitUntil('Echo guide in the main menu', async () => {
    const found = await menuLabels();
    return found.includes('Echo guide') ? found : null;
  });
  if (labels.indexOf('Echo guide') !== labels.indexOf('Help') + 1 || labels.indexOf('Help') < 0) {
    throw new Error(`Echo guide does not follow Help: ${labels.join(' | ')}`);
  }
  // The offline toasts may lie over the menu's foot: press it from the page.
  await app.run(`[...document.querySelectorAll('.menu button[role="menuitem"]')]
    .find((b) => b.textContent.trim() === 'Echo guide')?.click(); return 1`);
  const guide = await waitUntil('the guide length toast', async () =>
    value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent).find((t) => /^Echo guide: \\d+ characters$/.test(t)) ?? null`),
  );
  if (Number(guide.match(/\d+/)[0]) < 1000) throw new Error(`the guide text is too short: ${guide}`);
  console.log(`extension: main menu, "Echo guide" after "Help": toast ${JSON.stringify(guide)}`);

  // 24. The echo space.
  const railLabels = () => value(`[...document.querySelectorAll('nav.rail .rail-button')].map((b) => b.getAttribute('aria-label'))`);
  const pressed = () => value(`[...document.querySelectorAll('nav.rail .rail-button[aria-current="page"]')].map((b) => b.getAttribute('aria-label'))`);
  const mailVisible = () => value(`(() => {
    const main = document.querySelector('main.content:not(.extension-space):not(.contacts-pane)');
    const folders = document.querySelector('.folder-pane');
    return Boolean(main && main.offsetParent !== null && folders && folders.offsetParent !== null);
  })()`);
  const spaceTold = () => text('.extension-space .echo-space-told');
  const rail = await railLabels();
  if (rail.join('|') !== 'Compose|Mail|Contacts|Echo space') throw new Error(`the rail is ${rail.join(' | ')}`);
  if (!(await mailVisible())) throw new Error('the mail is not on screen before the space');
  await app.click(await element('nav.rail .rail-button[aria-label="Echo space"]'));
  await waitUntil('the echo space', () => value(`Boolean(document.querySelector('main.extension-space[aria-label="Echo space"] .echo-space'))`));
  await waitUntil('the echo space to hear it was shown', async () => (await spaceTold()) === 'Echo space told: shown 1, left 0');
  const shownState = {
    pressed: await pressed(),
    mailVisible: await mailVisible(),
    keyboardInSpace: await value(`document.querySelector('main.extension-space').contains(document.activeElement)`),
    told: await spaceTold(),
  };
  if (shownState.pressed.join('|') !== 'Echo space' || shownState.mailVisible || !shownState.keyboardInSpace) {
    throw new Error(`the echo space is not shown alone: ${JSON.stringify(shownState)}`);
  }
  console.log(`extension: echo space shown from the rail: ${JSON.stringify(shownState)}`);
  await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
  await app.click(await element('.extension-space .echo-space-toast'));
  await waitUntil('the echo space toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent === 'Echo space shown')`),
  );
  console.log('extension: echo space button, toast "Echo space shown"');
  await app.click(await element('nav.rail .rail-button[aria-label="Mail"]'));
  await waitUntil('the mail back', async () => (await mailVisible()) && !(await value(`Boolean(document.querySelector('.extension-space'))`)));
  const backState = { pressed: await pressed(), mailVisible: await mailVisible(), rows: await rows() };
  if (backState.pressed.join('|') !== 'Mail') throw new Error(`after Mail the rail presses ${backState.pressed.join(' | ')}`);
  console.log(`extension: rail Mail returned to the mail: ${JSON.stringify(backState)}`);
  // The palette's entry shows it again; the rules were told it left in between.
  // Ctrl+K opens the palette.
  await app.request('POST', '/actions', {
    actions: [
      {
        type: 'key',
        id: 'keyboard',
        actions: [
          { type: 'keyDown', value: '\uE009' },
          { type: 'keyDown', value: 'k' },
          { type: 'keyUp', value: 'k' },
          { type: 'keyUp', value: '\uE009' },
        ],
      },
    ],
  });
  await app.type(await waitUntil('the palette field', () => element('.palette-field input').catch(() => null)), 'echo space');
  const spaceRow = `[...document.querySelectorAll('.palette-rows [role="option"]')]
    .find((row) => row.querySelector('.palette-label')?.textContent === 'Show Echo space')`;
  await waitUntil('"Show Echo space" in the palette', () => value(`Boolean(${spaceRow})`));
  await app.run(`${spaceRow}.click(); return 1`);
  await waitUntil('the echo space from the palette', async () => (await spaceTold()) === 'Echo space told: shown 2, left 1');
  console.log(`extension: palette "Show Echo space" showed it again: ${JSON.stringify(await spaceTold())}, pressed ${JSON.stringify(await pressed())}`);
  // 28. A toast with the extension's own button, and Activity Log rows (B7.2). "Show" is found by its
  // text: Undo shares the button's class.
  const toastIs = (what) =>
    waitUntil(`the toast "${what}"`, () =>
      value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent === ${JSON.stringify(what)})`),
    );
  const buttonsOfToast = (what) =>
    value(`(() => {
      const toast = [...document.querySelectorAll('.toast')].find((t) => t.querySelector('.toast-text')?.textContent === ${JSON.stringify(what)});
      return toast ? [...toast.querySelectorAll('.toast-button')].map((b) => b.textContent) : null;
    })()`);
  const pressShow = (what) =>
    app.run(`const toast = [...document.querySelectorAll('.toast')].find((t) => t.querySelector('.toast-text')?.textContent === ${JSON.stringify(what)});
      [...toast.querySelectorAll('.toast-button')].find((b) => b.textContent === 'Show').click(); return 1`);
  const shownBy = [];
  for (const n of [1, 2]) {
    await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
    await app.click(await element('.extension-space .echo-space-activity'));
    const labels = await waitUntil('the toast with a button', () => buttonsOfToast('Echo toast with button'));
    if (labels.join('|') !== 'Show') throw new Error(`the extension's toast has the buttons ${labels.join(' | ')}`);
    await pressShow('Echo toast with button');
    await toastIs(`Echo shown: ${n}`);
    shownBy.push(`Echo shown: ${n}`);
  }
  console.log(`extension: toast with the extension's own button "Show" gave its payload back, twice: ${JSON.stringify(shownBy)}`);
  // 27. The rules open their own Preferences page at a focus.
  await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
  await app.click(await element('.extension-space .echo-open-page'));
  const pageFocus = await waitUntil('the Echo page at its focus', async () =>
    (await value(`document.querySelector('.prefs-dialog .extension-page[data-extension="echo"] .echo-focus')?.textContent ?? ''`)) || null,
  );
  if (pageFocus !== 'Echo focus: echo-focus (1)') throw new Error(`the Echo page opened with ${pageFocus}`);
  const selectedTab = await value(`[...document.querySelectorAll('.prefs-tabs [aria-selected="true"]')].map((b) => b.textContent)`);
  if (selectedTab.join('|') !== 'Echo') throw new Error(`the selected tab is ${selectedTab.join(' | ')}`);
  console.log(`extension: "Echo settings" opened Preferences at the Echo page: ${JSON.stringify({ pageFocus, selectedTab })}`);
  await closePreferences();
  await app.click(await element('nav.rail .rail-button[aria-label="Mail"]'));
  await waitUntil('the mail back after the palette', () => mailVisible());
  // 28 (continued). The rows the two presses wrote: the one with a repeat key once, the other twice, and no
  // password in any title.
  await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
  await app.run(`document.querySelector('.status-activity').click(); return 1`);
  await waitUntil('the activity dialog', () => value(`Boolean(document.querySelector('.activity'))`));
  const activityTitles = await value(`[...document.querySelectorAll('.activity-row-title')].map((t) => t.textContent).filter((t) => t.startsWith('Echo account'))`);
  const everyRow = await value(`document.querySelector('.activity').textContent`);
  const upToDate = activityTitles.filter((t) => t === 'Echo account · Echo up to date').length;
  const reached = activityTitles.filter((t) => t === 'Echo account · Echo reached https://echo.example/feed').length;
  if (upToDate !== 1 || reached !== 2 || activityTitles.length !== 3) throw new Error(`the echo rows are ${JSON.stringify(activityTitles)}`);
  if (everyRow.includes('pw-PLANTED') || everyRow.includes('echo-user')) throw new Error('an address kept its user name in the Activity Log');
  console.log(`extension: Activity Log rows from the extension: ${JSON.stringify({ upToDate, reached, rows: activityTitles })}`);
  await app.run(`document.querySelector('.activity-close').click(); return 1`);
  await waitUntil('the activity dialog to close', async () => !(await value(`Boolean(document.querySelector('.activity'))`)));

  // 3. The Echo row: the Inbox's first three messages.
  await app.click(await byXpath('the Echo row', `//button[contains(@class,"extension-row")][.//span[.="Echo"]]`));
  await waitUntil('three messages in the Echo list', async () => (await rows()) === 3);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  if ((await rows()) !== 3) throw new Error(`the Echo list holds ${await rows()} messages`);

  // 4. The row menu offers "Echo". The offline toasts lie over the window's foot, where
  // the menu's last item is: close them first.
  const closeToasts = () =>
    waitUntil('the toasts to be closed', async () => {
      await app.run(`document.querySelectorAll('.toast-close').forEach((button) => button.click()); return 1`);
      return (await value(`document.querySelectorAll('.toast').length`)) === 0;
    });
  const openMenuOf = (selector) =>
    app.run(`
      const target = document.querySelector('${selector}');
      target.scrollIntoView({ block: 'center' });
      const { x, y } = target.getBoundingClientRect();
      target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x + 40, clientY: y + 10 }));
      return 1;`);
  await closeToasts();
  await openMenuOf('.message-list .row:not(.placeholder)');
  await waitUntil('Echo in the row menu', () =>
    value(`[...document.querySelectorAll('.menu button[role="menuitem"]')].some((b) => b.textContent.trim() === 'Echo')`),
  );
  await app.click(await byXpath('Echo in the row menu', `//button[@role="menuitem"][.="Echo" or .//*[.="Echo"]]`));
  await waitUntil('the Echo toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent.startsWith('Echo: '))`),
  );
  // The rules were given the selected message's facts, one message.
  const echoed = await value(`[...document.querySelectorAll('.toast-text')].map((t) => t.textContent).find((t) => t.startsWith('Echo: '))`);
  if (echoed !== 'Echo: 1 message(s)') throw new Error(`the Echo toast: ${JSON.stringify(echoed)}`);
  console.log(`extension: row menu "Echo", toast "${echoed}"`);

  const toastStarting = (what) =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent.startsWith(${JSON.stringify(what)}))`);
  const toast = (what) => waitUntil(`the toast "${what}"`, () => toastStarting(what));
  const press = (script, what) =>
    waitUntil(what, () => value(`(() => { const found = ${script}; found?.click(); return Boolean(found); })()`));
  const rowMenuItem = (label) =>
    `[...document.querySelectorAll('.menu button[role="menuitem"]')].find((b) => b.textContent.trim() === ${JSON.stringify(label)})`;
  const closeMenu = async () => {
    await app.run(`document.querySelector('.menu').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); return 1`);
    await waitUntil('the menu to close', async () => !(await value(`Boolean(document.querySelector('.menu'))`)));
  };
  const runFromRowMenu = async (label) => {
    await closeToasts();
    await openMenuOf('.message-list .row:not(.placeholder)');
    await press(rowMenuItem(label), `${label} in the row menu`);
  };
  const pressDialogButton = (label) =>
    press(
      `[...document.querySelectorAll('.dialog button')].find((b) => b.textContent === ${JSON.stringify(label)})`,
      `the dialog's ${label}`,
    );
  const askedEcho = () => waitUntil('the date and time question', async () => (await text('.dialog h2')) === 'Echo when?');
  const answered = () => waitUntil('the question to close', async () => !(await value(`Boolean(document.querySelector('.dialog'))`)));
  // React reads an input's value from its own setter and an input event.
  const fill = (selector, wanted) =>
    app.run(`
      const input = document.querySelector('${selector}');
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '${wanted}');
      input.dispatchEvent(new Event('input', { bubbles: true }));
      return 1;`);

  // 9. The reader bar, only over mail opened in the Echo list.
  const openFirstRow = async () => app.click(await element('.message-list .row:not(.placeholder)'));
  const hasBar = () => value(`Boolean(document.querySelector('.reader .echo-bar'))`);
  await closeToasts();
  await openFirstRow();
  await app.click(await waitUntil('the Echo bar', () => element('.echo-bar-run').catch(() => null)));
  await waitUntil('the Echo bar toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent === 'Echo bar ran')`),
  );
  // 12. A notification of the extension's own.
  const noticed = await text('.reader .reader-subject');
  await closeToasts();
  await app.click(await element('.echo-bar-notify'));
  const notice = await waitUntil('the echo notification', () =>
    desktopBusRecords('notify').find((record) => record.summary === 'Echo notice'),
  );
  if (notice.body !== 'From the echo bar') throw new Error(`the notification says ${JSON.stringify(notice.body)}`);
  console.log(`extension: notify, ${JSON.stringify({ summary: notice.summary, body: notice.body })}`);

  // 13. A date and time from a preset, then Undo.
  await runFromRowMenu('Echo when…');
  await askedEcho();
  await pressDialogButton('Echo Monday');
  await answered();
  await toast('Echo at 2030-01-07 00:00');
  console.log('extension: ask with a preset, toast "Echo at 2030-01-07 00:00"');
  await press(
    `[...document.querySelectorAll('.toast')].find((t) => t.querySelector('.toast-text').textContent.startsWith('Echo at'))?.querySelector('.toast-button')`,
    'Undo on the echo toast',
  );
  await toast('Echo undone: 2030-01-07 00:00');
  console.log('extension: Undo, toast "Echo undone: 2030-01-07 00:00"');

  // 14. A typed date and time; the first is too early for the extension.
  await runFromRowMenu('Echo when…');
  await askedEcho();
  await fill('.dialog input[type="date"]', '2029-02-03');
  await fill('.dialog input[type="time"]', '17:45');
  await pressDialogButton('Echo it');
  await waitUntil('the refusal', async () => (await text('.dialog-error')) === 'Echo needs 2030 or later');
  await fill('.dialog input[type="date"]', '2030-02-03');
  await fill('.dialog input[type="time"]', '17:45');
  await pressDialogButton('Echo it');
  await answered();
  await toast('Echo at 2030-02-03 17:45');
  console.log('extension: ask with a typed time, refused once, toast "Echo at 2030-02-03 17:45"');

  // 15. Activating a row opens the extension's draft, not a message window.
  await closeToasts();
  await app.run(`document.querySelector('.message-list .row:not(.placeholder)').dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); return 1`);
  const draftSubject = () =>
    value(`[...document.querySelectorAll('.composer:not([hidden]) label')].find((l) => l.textContent.startsWith('Subject'))?.querySelector('input').value ?? ''`);
  await waitUntil('the echo draft', async () => (await draftSubject()) === 'Echo draft');
  console.log('extension: activate, the composer holds "Echo draft"');
  await app.click(await element('.composer [aria-label="Discard Draft"]'));
  await waitUntil('the discard question', async () => (await text('.dialog h2')) === 'Discard draft?');
  await app.click(await element('.dialog-buttons .destructive'));
  await waitUntil('the composer to close', async () => !(await value(`Boolean(document.querySelector('.composer'))`)));

  // 18. "Echo later…" from the Send menu.
  await closeToasts();
  await app.click(await element('.rail-button[aria-label="Compose"]'));
  const to = await waitUntil('the composer', () => element('.composer input[aria-label="To"]').catch(() => null));
  await app.type(to, 'bob@example.com');
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), 'Echo later check');
  await app.type(await element('textarea[aria-label="Message body"]'), 'See you');
  await app.click(await element('.composer-send-more'));
  await press(
    `[...document.querySelectorAll('.composer-send-choices button[role="menuitem"]')].find((b) => b.textContent === 'Echo later…')`,
    'Echo later… in the Send menu',
  );
  await askedEcho();
  await pressDialogButton('Echo Monday');
  await answered();
  await toast('Echo later: Echo later check');
  await waitUntil('the composer to close after Echo later', async () => !(await value(`Boolean(document.querySelector('.composer'))`)));
  // A send would have failed at once offline; give it a moment to show.
  await new Promise((resolve) => setTimeout(resolve, 1000));
  for (const sent of ['Sending', 'Send failed', 'Message sent']) {
    if (await toastStarting(sent)) throw new Error(`the app sent the message: "${sent}" toast`);
  }
  console.log('extension: send menu, "Echo later…" closed the composer, toast "Echo later: Echo later check", nothing sent');

  // 23. "Echo later…" with no subject: the send is stopped at Send's own question.
  await closeToasts();
  await app.click(await element('.rail-button[aria-label="Compose"]'));
  await app.type(await waitUntil('the composer', () => element('.composer input[aria-label="To"]').catch(() => null)), 'bob@example.com');
  await app.type(await element('textarea[aria-label="Message body"]'), 'See you');
  await app.click(await element('.composer-send-more'));
  await press(
    `[...document.querySelectorAll('.composer-send-choices button[role="menuitem"]')].find((b) => b.textContent === 'Echo later…')`,
    'Echo later… in the Send menu',
  );
  await askedEcho();
  await pressDialogButton('Echo Monday');
  await waitUntil('the no-subject question', async () => (await text('.dialog h2')) === 'Send Without a Subject?');
  await pressDialogButton('Keep Editing');
  await toast('Echo later cancelled');
  if (!(await value(`Boolean(document.querySelector('.composer'))`))) throw new Error('the composer closed although the send was cancelled');
  await app.click(await element('.composer [aria-label="Discard Draft"]'));
  await waitUntil('the discard question', async () => (await text('.dialog h2')) === 'Discard draft?');
  await app.click(await element('.dialog-buttons .destructive'));
  await waitUntil('the composer to close', async () => !(await value(`Boolean(document.querySelector('.composer'))`)));
  console.log('extension: "Echo later…" with no subject, Keep Editing, toast "Echo later cancelled", the composer stays');

  // 19. The composer tool, in the main window and in a window of its own.
  await closeToasts();
  const mainWindow = await app.request('GET', '/window');
  await app.click(await element('.rail-button[aria-label="Compose"]'));
  await waitUntil('the composer for the tool', () => element('.composer input[aria-label="To"]').catch(() => null));
  await app.type(await app.find('xpath', `//section[contains(@class,'composer')]//label[span='Subject']/input`), 'Echo tool check');
  // HTML, so the body the extension gives back must be made safe.
  await app.run(`const box = document.querySelector('.composer-format select');
    box.value = 'html';
    box.dispatchEvent(new Event('change', { bubbles: true })); return 1`);
  const editorHtml = async () => {
    await app.frame(await element('iframe.editor-frame'));
    try {
      return await value(`document.getElementById('editor')?.innerHTML ?? ''`);
    } finally {
      await app.topFrame();
    }
  };
  const editorText = async () => {
    await app.frame(await element('iframe.editor-frame'));
    try {
      return await value(`document.getElementById('editor')?.textContent ?? ''`);
    } finally {
      await app.topFrame();
    }
  };
  await waitUntil('the body in the editor', async () => {
    try {
      return (await editorHtml()) !== '';
    } catch {
      return false;
    }
  }, 30_000);
  await app.run(`document.querySelector('iframe.editor-frame').scrollIntoView({ block: 'center' }); return 1`);
  await app.frame(await element('iframe.editor-frame'));
  await app.run(`const box = document.getElementById('editor');
    box.focus();
    const range = document.createRange();
    range.selectNodeContents(box.firstElementChild ?? box);
    range.collapse(true);
    getSelection().removeAllRanges();
    getSelection().addRange(range); return 1`);
  await app.request('POST', '/actions', {
    actions: [{ type: 'key', id: 'keyboard', actions: [...'whisper'].flatMap((key) => [{ type: 'keyDown', value: key }, { type: 'keyUp', value: key }]) }],
  });
  await app.topFrame();
  await waitUntil('the typed word in the editor', async () => (await editorText()).includes('whisper'));
  const echoTool = async (where) => {
    await app.click(await waitUntil('the Echo tool button', () => element('.composer-tools button[aria-label="Echo tool (Ctrl+Shift+E)"]').catch(() => null)));
    const length = await waitUntil('the echo panel', async () => (await text('.echo-tool-length')) || null);
    const before = await editorHtml();
    await app.click(await element('.echo-upper'));
    await waitUntil('the body upper-cased', async () => {
      const after = await editorHtml();
      return after !== before && (await editorText()).includes('WHISPER');
    });
    const html = await editorHtml();
    if (/<script|onclick/i.test(html)) throw new Error(`the editor holds what the app must take out: ${html}`);
    if (!(await editorText()).endsWith('echo')) throw new Error(`the echo tail is missing: ${html}`);
    console.log(`extension: composer tool in ${where}: "${length}", the editor holds ${JSON.stringify(await editorText())}, no script or onclick`);
  };
  await echoTool('the main window');
  await app.click(await element('.composer button[aria-label="Open in New Window"]'));
  const ownWindow = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== mainWindow), 15_000);
  await app.request('POST', '/window', { handle: ownWindow });
  await waitUntil('the message in its window', () => value(`Boolean(document.querySelector('.composer iframe.editor-frame'))`), 15_000);
  await waitUntil('the body in its window', async () => {
    try {
      return (await editorText()).includes('WHISPER');
    } catch {
      return false;
    }
  }, 15_000);
  await echoTool('a window of its own');
  await app.click(await element('.composer [aria-label="Discard Draft"]'));
  await waitUntil('the discard question in its window', async () => (await text('.dialog h2')) === 'Discard draft?');
  await app.click(await element('.dialog-buttons .destructive'));
  await waitUntil('its window to close', async () => !(await app.windows()).includes(ownWindow), 15_000);
  await app.request('POST', '/window', { handle: mainWindow });

  // 16. Delete goes to the extension; nothing moves to Trash. The list has no
  // permanent delete.
  await closeToasts();
  await openMenuOf('.message-list .row:not(.placeholder)');
  await waitUntil('Delete Permanently disabled in the Echo list', () => value(`${rowMenuItem('Delete Permanently…')}?.disabled === true`));
  await closeMenu();
  await runFromRowMenu('Delete');
  await toast('Echo delete');
  await waitUntil('two rows in the Echo list', async () => (await rows()) === 2);
  if (await toastStarting('Moved to Trash')) throw new Error('the app deleted the message too');
  console.log('extension: delete, toast "Echo delete" and two rows left');

  await app.click(await element('.everything:not(.extension-row)'));
  await waitUntil('the Echo list to be left', async () => (await rows()) > 3);
  await closeToasts();
  await openFirstRow();
  await waitUntil('a message without the Echo bar', async () =>
    (await value(`Boolean(document.querySelector('.reader .reader-subject'))`)) && !(await hasBar()),
  );

  // 17. "Echo" is enabled only in the Echo list (4 ran it there).
  await closeToasts();
  await openMenuOf('.message-list .row:not(.placeholder)');
  await waitUntil('Echo disabled in the row menu', () => value(`${rowMenuItem('Echo')}?.disabled === true`));
  await waitUntil('Delete Permanently enabled outside the Echo list', () => value(`${rowMenuItem('Delete Permanently…')}?.disabled === false`));
  console.log('extension: enabled, "Echo" is disabled outside the Echo list; "Delete Permanently" is disabled only inside it');
  await closeMenu();

  // 12, the click: from another message, back to the notified one.
  await app.run(`[...document.querySelectorAll('.message-list .row:not(.placeholder)')].at(-1).click(); return 1`);
  await waitUntil('another message', async () => (await text('.reader .reader-subject')) !== noticed);
  await fakeDesktop('InvokeAction', gv.u(notice.id), gv.s('default'));
  await waitUntil('the notified message', async () => (await text('.reader .reader-subject')) === noticed);
  await waitUntil('the notification to be taken down', () =>
    desktopBusRecords('close-notification').some((record) => record.id === notice.id),
  );
  console.log(`extension: notify click opened ${JSON.stringify(noticed)}`);

  // 5. The section of saved searches: fold, unfold, reorder.
  const section = '.extension-section[aria-label="Echo searches"]';
  const names = () =>
    value(`[...document.querySelectorAll('${section} .extension-row > span:not(.badge)')].map((s) => s.textContent).join()`);
  const namesAre = (wanted) => waitUntil(`the rows ${wanted || '(none)'}`, async () => (await names()) === wanted);
  const searchRow = (title) =>
    byXpath(`the row ${title}`, `//button[contains(@class,"extension-row")][.//span[.="${title}"]]`);
  const toggleSection = async () => {
    await app.run(`document.querySelector('${section} .account-header').scrollIntoView({ block: 'center' }); return 1`);
    await app.click(await element(`${section} .account-header`));
  };
  await closeToasts();
  await namesAre('Echo starred,Echo unread');
  await toggleSection();
  await namesAre('');
  await toggleSection();
  await namesAre('Echo starred,Echo unread');
  const taken = await app.run(`
    const [starred, unread] = document.querySelectorAll('${section} .extension-row');
    const data = new DataTransfer();
    const fire = (target, type) => {
      const event = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data });
      return !target.dispatchEvent(event);
    };
    fire(unread, 'dragstart');
    const taken = fire(starred, 'dragover');
    fire(starred, 'drop');
    return taken;`);
  if (!taken) throw new Error('the row did not take the drag');
  await namesAre('Echo unread,Echo starred');

  // 6. A saved search fills its list and shows its query.
  const query = () => value(`document.querySelector('.search-field input').value`);
  await app.click(await searchRow('Echo starred'));
  await waitUntil('is:starred in the search field', async () => (await query()) === 'is:starred');
  await waitUntil('starred mail in the list', () =>
    value(`(() => {
      const listed = [...document.querySelectorAll('.message-list .row:not(.placeholder)')];
      return listed.length > 0 && listed.every((row) => row.querySelector('.col-star.flagged'));
    })()`),
  );

  // 7. Its row menu runs the extension's view action.
  await closeToasts();
  await openMenuOf(`${section} .extension-row[title="is:starred"]`);
  await app.click(await byXpath('Echo menu in the row menu', menuItem('Echo menu')));
  await waitUntil('the Echo menu toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent === 'Echo menu ran')`),
  );

  // 8. A search of its own, saved by the extension. From "Everything", since a
  // saved search's view would keep itself as the origin.
  await closeToasts();
  await app.click(await element('.everything:not(.extension-row)'));
  await waitUntil('the field to empty', async () => (await query()) === '');
  await app.type(await element('.search-field input'), 'lunch');
  await app.click(await waitUntil('the Save button', () => element('.search-save').catch(() => null)));
  await app.click(await byXpath('Save as echo', menuItem('Save as echo…')));
  await waitUntil('the echo overlay', async () => (await text('.echo-save-text')) === 'Echo save: lunch');
  await app.click(await element('.echo-save-close'));
  await waitUntil('the overlay to close', async () => !(await value(`Boolean(document.querySelector('.echo-save'))`)));

  // 11. Conversations mode: the Echo list (sent flat) still shows one row per message.
  await closeToasts();
  await app.click(await element('.everything:not(.extension-row)'));
  await waitUntil('the field to empty again', async () => (await query()) === '');
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
  await waitUntil('the Preferences window for Grouping', () => value(`Boolean(document.querySelector('.prefs-dialog'))`));
  await app.run(`[...document.querySelectorAll('.prefs-tabs button')].find((b) => b.textContent === 'General')?.click(); return 1`);
  const choiceOf = (title) =>
    value(`[...document.querySelectorAll('.prefs-dialog .choice-button')]
      .find((b) => b.querySelector('.row-title')?.textContent === '${title}')
      ?.querySelector('.choice-value')?.textContent ?? ''`);
  await app.click(await byXpath('the Grouping row', `//*[contains(@class,"prefs-dialog")]//button[contains(@class,"choice-button")][.//*[contains(@class,"row-title")][.="Grouping"]]`));
  await app.click(await byXpath('Conversations in the list', `//ul[contains(@class,"choice-popover")]//button[.//span[.="Conversations"]]`));
  await waitUntil('Grouping to show Conversations', async () => (await choiceOf('Grouping')) === 'Conversations');
  await closePreferences();
  const threadButtons = () => value(`document.querySelectorAll('.message-list .thread-slot button').length`);
  await app.click(await byXpath('the Echo row', `//button[contains(@class,"extension-row")][.//span[.="Echo"]]`));
  await waitUntil('three rows in the Echo list in Conversations mode', async () => (await rows()) === 3);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  const shown = {
    rows: await rows(),
    threadButtons: await threadButtons(),
    subjects: await value(`[...document.querySelectorAll('.message-list .row:not(.placeholder) .subject-line')].map((s) => s.textContent)`),
  };
  if (shown.rows !== 3) throw new Error(`the Echo list holds ${shown.rows} rows in Conversations mode`);
  console.log(`extension: Conversations mode, Echo list ${JSON.stringify(shown)}`);

  // 25. The echo space's document frame. Last: reading inside a frame leaves the list's keys dead.
  const counterHits = () => readFileSync(counterLog, 'utf8').split('\n').filter(Boolean);
  const openedLinks = () => readFileSync(process.env.E2E_OPENED_LOG, 'utf8').split('\n').filter(Boolean);
  const startUrl = await app.url();
  await app.click(await element('nav.rail .rail-button[aria-label="Echo space"]'));
  const frameSelector = '.echo-space-document iframe.extension-frame';
  const frameState = await waitUntil('the document frame', () =>
    value(`(() => {
      const frame = document.querySelector('${frameSelector}');
      return frame ? { src: frame.getAttribute('src'), sandbox: frame.getAttribute('sandbox'), title: frame.getAttribute('title'), referrer: frame.getAttribute('referrerpolicy') } : null;
    })()`),
  );
  if (!/^alcedo-mail:\/\/localhost\/ext\/echo\/hostile\?k=[0-9a-f]{32}$/.test(frameState.src)) {
    throw new Error(`the document frame's address is ${frameState.src}`);
  }
  if (frameState.sandbox !== 'allow-popups allow-popups-to-escape-sandbox' || frameState.referrer !== 'no-referrer') {
    throw new Error(`the document frame's flags: ${JSON.stringify(frameState)}`);
  }
  console.log('extension: document frame at /ext/echo/hostile with the mail frame\'s sandbox flags');
  // The frame's content, read from inside it.
  const inFrame = async (script) => {
    await app.frame(await element(frameSelector));
    try {
      return await app.run(script);
    } finally {
      await app.topFrame();
    }
  };
  const loaded = await waitUntil('the document to load in its frame', () =>
    inFrame(`const probe = document.getElementById('probe');
             return probe ? { text: probe.textContent, color: getComputedStyle(probe).color, cases: document.querySelectorAll('.case').length } : null;`).catch(() => null),
  );
  // Let the frame try everything it is going to try.
  await pause(1500);
  if (loaded.text !== 'Echo document' || loaded.color !== 'rgb(1, 2, 3)' || loaded.cases !== 10) {
    throw new Error(`the document did not load as sent: ${JSON.stringify(loaded)}`);
  }
  const planted = await inFrame(`return ['plantedScript', 'plantedHandler', 'plantedLink'].map((name) => typeof window[name])`);
  if (planted.join(',') !== 'undefined,undefined,undefined') throw new Error(`a planted function exists: ${planted}`);
  // Positive control: a function the driver itself plants is seen by the same `typeof`.
  const control = await inFrame(`window.plantedByDriver = function () {}; return typeof window.plantedByDriver`);
  if (control !== 'function') throw new Error(`the check cannot see a function in the frame: ${control}`);
  const top = await app.run(`return ['plantedScript', 'plantedHandler', 'plantedLink'].map((name) => typeof window[name])`);
  if (top.join(',') !== 'undefined,undefined,undefined') throw new Error(`a planted function reached the page: ${top}`);
  if (await app.alertOpen()) throw new Error('a dialog opened from the document');
  const blocked = counterHits();
  if (blocked.length > 0) throw new Error(`the request counter saw the document: ${blocked.join(', ')}`);
  if ((await app.url()) !== startUrl) throw new Error(`the window navigated to ${await app.url()}`);
  if ((await app.windows()).length !== 1) throw new Error(`${(await app.windows()).length} windows open`);
  // Positive control: the counter does see a connection made on purpose.
  await new Promise((resolve, reject) => {
    const socket = net.connect(18443, '127.0.0.1', () => resolve(socket.destroy()));
    socket.on('error', reject);
  });
  await waitUntil('the counter to see the control connection', () => (counterHits().length > 0 ? counterHits() : null));
  console.log(`extension: document frame, the counter saw nothing (control saw ${JSON.stringify(counterHits())}), no dialog, no navigation, planted functions ${JSON.stringify(planted)}`);

  // Links: the plain one reaches the opener through the link rules, once; the script link, never.
  await app.run(`document.querySelector('${frameSelector}').scrollIntoView({ block: 'end' })`);
  const clickInFrame = async (selector) => {
    await app.frame(await element(frameSelector));
    try {
      await app.click(await element(selector));
    } finally {
      await app.topFrame();
    }
  };
  const before = openedLinks().length;
  await clickInFrame('#script-link');
  await pause(1500);
  if (openedLinks().length !== before) throw new Error(`the script link opened ${openedLinks().slice(before)}`);
  await clickInFrame('#file-link');
  await pause(1500);
  if (openedLinks().length !== before) throw new Error(`the file link opened ${openedLinks().slice(before)}`);
  if (await value(`Boolean(document.querySelector('.composer'))`)) throw new Error('the file link started a message');
  await clickInFrame('#plain-link');
  const links = await waitUntil('the opener call', () => (openedLinks().length > before ? openedLinks().slice(before) : null));
  await pause(1500);
  const linksNow = openedLinks().slice(before);
  if (linksNow.length !== 1 || linksNow[0] !== 'https://example.org/echo-link') {
    throw new Error(`the opener got ${JSON.stringify(linksNow)}`);
  }
  if (await app.alertOpen()) throw new Error('a dialog opened from a link');
  if (await value(`Boolean(document.querySelector('[role=alertdialog]'))`)) throw new Error('a link asked a question');
  if ((await app.url()) !== startUrl || (await app.windows()).length !== 1) throw new Error('a link moved the window');
  console.log(`extension: document frame links, the plain link reached the opener once ${JSON.stringify(links)}, the script link and the file link opened nothing`);
  // 31. The mailto: link, last: it brings the mail forward with a message to its address.
  if (!(await value(`Boolean(document.querySelector('main.extension-space'))`))) throw new Error('the space went before the mail link');
  await clickInFrame('#mail-link');
  const mailTo = await waitUntil('a message on screen', () =>
    value(`(() => {
      const composer = document.querySelector('.composer:not([hidden])');
      if (!composer || composer.offsetParent === null) return null;
      return [...composer.querySelectorAll('.recipient-field[data-field="to"] .recipient-chip-name')].map((chip) => chip.textContent);
    })()`),
  );
  if (JSON.stringify(mailTo) !== JSON.stringify(['echo-notes@example.com'])) throw new Error(`the mail link wrote to ${JSON.stringify(mailTo)}`);
  if (await value(`Boolean(document.querySelector('main.extension-space'))`)) throw new Error('the space stayed over the message');
  if (openedLinks().length !== before + 1) throw new Error(`the mail link reached the opener: ${openedLinks().slice(before)}`);
  if (await app.alertOpen()) throw new Error('a dialog opened from the mail link');
  if ((await app.url()) !== startUrl || (await app.windows()).length !== 1) throw new Error('the mail link moved the window');
  console.log(`extension: document frame mailto: link, a message to ${JSON.stringify(mailTo)} on screen, the space left, the opener untouched`);
  // 32. Help from the extension's page.
  const main = await app.request('GET', '/window');
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
  await waitUntil('the Preferences window for help', () => value(`Boolean(document.querySelector('.prefs-dialog'))`));
  await app.run(`[...document.querySelectorAll('.prefs-tabs button')].find((b) => b.textContent === 'Echo')?.click(); return 1`);
  await waitUntil('the Echo page for help', () => value(`Boolean(document.querySelector('.extension-page[data-extension="echo"] .echo-help'))`));
  let helpWindow = null;
  /** The help window's address, the section marked in its nav and the heading of `section`, read from
   * inside it; the main window is current again afterwards. */
  const helpShows = async (section) => {
    await app.request('POST', '/window', { handle: helpWindow });
    try {
      return {
        url: await app.url(),
        marked: await value(`[...document.querySelectorAll('nav a.active')].map((a) => a.getAttribute('href')).join(',')`),
        heading: await value(`document.querySelector('section#${section} h2')?.textContent ?? null`),
      };
    } finally {
      await app.request('POST', '/window', { handle: main });
    }
  };
  const helpAt = (what, section, heading) =>
    waitUntil(`help at #${section} (${what})`, async () => {
      helpWindow ??= (await app.windows()).find((handle) => handle !== main) ?? null;
      if (!helpWindow) return null;
      const shown = await helpShows(section);
      const page = /^alcedo-mail:\/\/localhost\/help\/\?theme=(light|dark)#/;
      return page.test(shown.url) && shown.url.endsWith(`#${section}`) && shown.marked === `#${section}` && shown.heading === heading
        ? shown
        : null;
    }, 15_000);
  await app.run(`document.querySelector('.echo-help').click(); return 1`);
  const ownSection = await helpAt('Echo help', 'echo-guide', 'Echo guide');
  await app.run(`document.querySelector('.echo-help-topic').click(); return 1`);
  const topic = await helpAt('Echo help topic', 'rules', 'Message rules');
  await app.run(`document.querySelector('.echo-help-unknown').click(); return 1`);
  await pause(1500);
  const afterUnknown = await helpShows('rules');
  if (!afterUnknown.url.endsWith('#rules') || afterUnknown.marked !== '#rules') throw new Error(`text that is no section moved help: ${JSON.stringify(afterUnknown)}`);
  if ((await app.windows()).length !== 2) throw new Error(`${(await app.windows()).length} windows after help`);
  if (await app.alertOpen()) throw new Error('a dialog opened from the help requests');
  await app.request('POST', '/window', { handle: helpWindow });
  try {
    await app.click(await element('nav a[href="#echo-guide"]'));
  } finally {
    await app.request('POST', '/window', { handle: main });
  }
  const navLink = await helpAt('its nav link', 'echo-guide', 'Echo guide');
  console.log(
    `extension: help from the page, own section ${JSON.stringify(ownSection.url)}, topic ${JSON.stringify(topic.url)}, ` +
      `"javascript:alert(1)" opened nothing (still ${JSON.stringify(afterUnknown.url)}, 2 windows), the page's nav link ${JSON.stringify(navLink.url)}`,
  );
} finally {
  await app.close();
}
console.log('extension: ok');
