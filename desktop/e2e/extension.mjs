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
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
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
  for (const n of [1, 2]) {
    await app.click(await element('.echo-ping'));
    await waitUntil(`"Pong ${n}"`, async () => (await text('.echo-answer')) === `Pong ${n}`);
  }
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
  await closePreferences();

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

  // 9. The reader bar, only over mail opened in the Echo list.
  const openFirstRow = async () => app.click(await element('.message-list .row:not(.placeholder)'));
  const hasBar = () => value(`Boolean(document.querySelector('.reader .echo-bar'))`);
  await closeToasts();
  await openFirstRow();
  await app.click(await waitUntil('the Echo bar', () => element('.echo-bar-run').catch(() => null)));
  await waitUntil('the Echo bar toast', () =>
    value(`[...document.querySelectorAll('.toast-text')].some((t) => t.textContent === 'Echo bar ran')`),
  );
  await app.click(await element('.everything:not(.extension-row)'));
  await waitUntil('the Echo list to be left', async () => (await rows()) > 3);
  await closeToasts();
  await openFirstRow();
  await waitUntil('a message without the Echo bar', async () =>
    (await value(`Boolean(document.querySelector('.reader .reader-subject'))`)) && !(await hasBar()),
  );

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
} finally {
  await app.close();
}
console.log('extension: ok');
