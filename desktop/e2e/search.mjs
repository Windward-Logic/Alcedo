// Search in the real app on mock data: type `from:` and a name and get that
// person's mail, narrow it with a filter button, look in all mail, and leave
// again. Run with ALCEDO_MOCK=1 ... run-e2e.sh search.mjs. With
// E2E_LIST_MODE=conversation the list is grouped (the script writes the
// throwaway settings file), and the demo conversation must come up as one row.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const grouped = process.env.E2E_LIST_MODE === 'conversation';
const ENTER = '\uE007';
const TAB = '\uE004';
const ESCAPE = '\uE00C';

// The mock run's layout (settings_store::mock_defaults), with the reader
// beside the list: the list then has the height to draw every result.
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({
    reading_pane: 'right',
    folder_pane_accounts: 'stacked',
    window_width: 1600,
    window_height: 900,
    message_list_mode: grouped ? 'conversation' : 'flat',
  }),
);

const app = await openApp(application);
try {
  const find = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await find(selector));
  const typeIn = async (keys) => app.type(await find('.search-field input'), keys);
  const fieldText = () => app.run(`return document.querySelector('.search-field input').value`);
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const rowCount = async () =>
    Number(await app.run(`return document.querySelector('.message-list')?.getAttribute('aria-rowcount') ?? 'NaN'`));
  const headers = () => app.run(`return [...document.querySelectorAll('.list-header [role=columnheader]')].map((c) => c.getAttribute('aria-label'))`);
  const rows = () =>
    app.run(`return [...document.querySelectorAll('.row:not(.placeholder)')].map((row) => ({
      from: row.querySelector('.col-from')?.textContent ?? '',
      folder: row.querySelector('.col-folder')?.textContent ?? '',
      account: row.querySelector('.col-account')?.textContent ?? '',
      subject: row.querySelector('.subject-line')?.textContent ?? '',
      unread: row.classList.contains('unread'),
      selected: row.classList.contains('selected'),
      expanded: row.querySelector('.thread-slot .cell-button')?.getAttribute('aria-expanded') ?? null,
    }))`);
  /** What the page shows, for a message when a wait runs out. */
  const shownNow = async () =>
    JSON.stringify({
      field: await fieldText(),
      status: await text('.status-folder'),
      rowCount: await rowCount(),
      rows: await rows(),
    });
  /** `waitUntil`, saying what the page showed when it gave up. */
  const waitFor = async (what, check, timeoutMs) => {
    try {
      return await waitUntil(what, check, timeoutMs);
    } catch (error) {
      throw new Error(`${error.message}; the page showed ${await shownNow()}`, { cause: error });
    }
  };
  /** The rows once every one of them passes `check`. */
  const rowsThatAll = (what, check) =>
    waitFor(what, async () => {
      const shown = await rows();
      return shown.length > 0 && shown.length === (await rowCount()) && shown.every(check) ? shown : null;
    });
  /** The field reads `query` and the list is the search's: the status bar
   * names it, so the rows are its results and not the last list's. */
  const searched = (query, place) =>
    waitFor(`the search for ${query}`, async () =>
      (await fieldText()) === query && (await text('.status-folder')) === `Search · ${place}`);
  /** Out of search: the field is empty, the status bar names the view again
   * and the list has its rows back. A row count alone can match a search
   * whose results happen to be as many. */
  const leftSearch = () =>
    waitFor('the search to end', async () =>
      (await fieldText()) === '' &&
      (await text('.status-folder')) === 'Everything' &&
      (await rowCount()) === before.count);

  await waitUntil('the inbox', async () => (await rows()).length > 0, 30_000);
  const before = { count: await rowCount(), headers: await headers() };
  if (before.headers.includes('Folder')) throw new Error('Folder shows before searching');

  // Suggestions: a few letters offer the operator, Tab writes it, and its
  // values follow. Escape closes the list and keeps the text.
  const offered = () => app.run(`return [...document.querySelectorAll('.search-suggestions [role=option]')].map((o) => o.textContent)`);
  const offers = (what, check) => waitUntil(what, async () => check(await offered()));
  await typeIn('fr');
  await offers('from: offered', (items) => items.length === 1 && items[0].startsWith('from:'));
  await typeIn(TAB);
  await waitUntil('the operator written', async () => (await fieldText()) === 'from:');
  await offers('people offered', (items) => items.length > 1 && items.every((item) => item.includes('@')));
  await typeIn(ESCAPE);
  await offers('the list closed', (items) => items.length === 0);
  if ((await fieldText()) !== 'from:') throw new Error('Escape emptied the field with the list');
  await clickOn('.search-clear');
  await leftSearch();

  // from: and a name, typed. Each account's inbox holds Sam's invoice and
  // API question, and Alice's also has Sam's contract and Sam's answer
  // about lunch: eight messages from three accounts, with the Folder and
  // Account columns added.
  await typeIn('from:sam');
  await searched('from:sam', 'Everything');
  const sam = await rowsThatAll("only Sam's mail", (row) => row.from === 'Sam Rivera');
  await textIs('.status-folder', 'Search · Everything');
  const accounts = [...new Set(sam.map((row) => row.account))].sort();
  const invoices = sam.filter((row) => row.subject === 'Invoice #1042 attached');
  if (sam.length !== 8 || accounts.length !== 3 || invoices.length !== 3) {
    throw new Error(`from:sam found ${JSON.stringify(sam)}`);
  }
  if (!sam.every((row) => row.folder === 'Inbox')) throw new Error(`not all inbox: ${JSON.stringify(sam)}`);
  const shown = await headers();
  for (const column of ['Folder', 'Account', 'Account chip']) {
    if (!shown.includes(column)) throw new Error(`no ${column} column: ${shown}`);
  }

  // As in GNOME, the open mail left the results, so the first one is opened.
  await waitUntil('the first result to open', async () => (await rows())[0]?.selected);

  // Alice wrote to Sam (her demo Sent mail), so the field still offers him, and
  // that list lies over the filter buttons: Escape closes it and keeps the text.
  if ((await offered()).length > 0) {
    await typeIn(ESCAPE);
    await offers('the list closed', (items) => items.length === 0);
  }
  // A filter button writes its operator into the field.
  await clickOn('.search-toggle[aria-label="Unread"]');
  await waitUntil('the operator in the field', async () => (await fieldText()) === 'from:sam is:unread');
  // Search opens the first result by itself, and nobody picked it: even that
  // row is still unread.
  const unread = await rowsThatAll('only unread mail', (row) => row.unread && row.from === 'Sam Rivera');
  if (unread.length >= sam.length) throw new Error('the filter did not narrow the results');
  await waitUntil('the first unread result to open', async () => (await rows())[0]?.selected);
  await pause(500);
  if (!(await rows())[0].unread) throw new Error('search marked its own pick read');
  // A click on the row already open is a pick.
  await clickOn('.row:not(.placeholder)');
  await waitUntil('the clicked result to read as read', async () => {
    const [first] = await rows();
    return first.selected && !first.unread;
  });
  await clickOn('.search-toggle[aria-label="Unread"]');
  await waitUntil('the operator gone', async () => (await fieldText()) === 'from:sam');
  await waitUntil('all eight again', async () => (await rowCount()) === sam.length);

  // All mail: Priya wrote to the inboxes only, but "me" also has sent mail,
  // which the inbox search cannot find.
  await clickOn('.search-clear');
  await leftSearch();
  if ((await headers()).includes('Folder')) throw new Error('Folder stays after searching');
  await typeIn('subject:kickoff' + ENTER);
  const inboxOnly = await rowsThatAll('kickoff mail', (row) => row.subject.includes('kickoff'));
  await clickOn('.search-group .search-scope:nth-child(2)');
  await textIs('.status-folder', 'Search · All mail');
  const everywhere = await waitUntil('more from all mail', async () => {
    const found = await rows();
    return found.length > inboxOnly.length ? found : null;
  });
  if (!everywhere.some((row) => row.folder !== 'Inbox')) throw new Error('all mail found only inboxes');

  // Escape leaves, and the inbox is as it was.
  await typeIn(ESCAPE);
  await waitUntil('the inbox after Escape', async () => (await rowCount()) === before.count);
  await textIs('.status-folder', 'Everything');
  if ((await fieldText()) !== '') throw new Error('the field kept its text');

  // The demo conversation of three, found by a word in its subject.
  await typeIn('lunch');
  await pause(500);
  const lunch = await rowsThatAll('lunch mail', (row) => row.subject.includes('Team lunch'));
  const conversations = lunch.filter((row) => row.expanded !== null);
  if (grouped ? conversations.length !== 1 : conversations.length !== 0) {
    throw new Error(`lunch rows: ${JSON.stringify(lunch)}`);
  }
  if (grouped) {
    await clickOn('.row .thread-slot .cell-button');
    await waitUntil('the replies to show', async () => (await rowCount()) === lunch.length + 2);
  }

  console.log(JSON.stringify({ result: 'PASSED', grouped, sam: sam.length, unread: unread.length, lunch: lunch.length }));
} finally {
  await app.close();
}
