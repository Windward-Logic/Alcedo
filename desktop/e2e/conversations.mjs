// The list grouped into conversations, in the real app on mock data. The
// script writes the throwaway settings file before the app starts, so the run
// opens grouped without touching any real settings. The demo data holds one
// conversation of three ("Team lunch on Friday?"): it must be one row with an
// expander, open to three rows and close again, and deleting the collapsed row
// takes its first message only, which Undo brings back. The unread dot on the
// collapsed row speaks for the whole conversation: a reply marked unread shows
// on it, and one click on it reads every message. Run with
// ALCEDO_MOCK=1 ... run-e2e.sh conversations.mjs.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const SUBJECT = 'Team lunch on Friday?';
const DELETE = '';

// The mock run's layout (settings_store::mock_defaults), grouped.
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({
    reading_pane: 'bottom',
    folder_pane_accounts: 'stacked',
    window_width: 1600,
    window_height: 900,
    message_list_mode: 'conversation',
  }),
);

const app = await openApp(application);
try {
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const clickOn = async (selector) => app.click(await app.find('css selector', selector));
  const keyInList = async (keys) => app.type(await app.find('css selector', '.list-scroll'), keys);
  /** Rows on screen in the list, against messages in the view. */
  const rowCount = async () => Number(await app.run(`return document.querySelector('.message-list')?.getAttribute('aria-rowcount') ?? 'NaN'`));
  const messageCount = async () => Number((await text('.status-selection')).split(' of ')[1] ?? 'NaN');
  /** Each row whose subject is the conversation's, with its expander state. */
  const lunchRows = () =>
    app.run(`return [...document.querySelectorAll('.row:not(.placeholder)')]
      .filter((row) => row.querySelector('.subject-line')?.textContent.endsWith(${JSON.stringify(SUBJECT)}))
      .map((row) => ({
        index: Number(row.getAttribute('aria-rowindex')),
        expanded: row.querySelector('.thread-slot .cell-button')?.getAttribute('aria-expanded') ?? null,
      }))`);
  const conversationRow = async () => (await lunchRows()).find((row) => row.expanded !== null);
  const expander = (index) => `.row[aria-rowindex="${index}"] .thread-slot .cell-button`;

  // Grouped: the conversation is one row with a closed expander, so the list
  // has two rows fewer than the view has messages.
  const first = await waitUntil('a conversation row', conversationRow, 30_000);
  if (first.expanded !== 'false') throw new Error(`the conversation opens ${first.expanded}`);
  const messages = await messageCount();
  await waitUntil(`${messages - 2} rows for ${messages} messages`, async () => (await rowCount()) === messages - 2);

  // Open: the replies come in under it; close: they go again.
  await clickOn(expander(first.index));
  await waitUntil('the replies to show', async () => (await rowCount()) === messages);
  // The row count changes before the rows themselves are fetched again.
  await waitUntil('both replies under the conversation', async () => {
    const under = (await lunchRows()).filter((row) => row.index > first.index && row.index <= first.index + 2);
    return under.length === 2;
  });
  await clickOn(expander(first.index));
  await waitUntil('the replies to fold', async () => (await rowCount()) === messages - 2);

  // The unread dot of a collapsed conversation reads all of it: mark a reply
  // unread, fold the conversation, and the row shows the dot; one click on it
  // and no message of the conversation is unread any more.
  const dotOf = (index) => `.row[aria-rowindex="${index}"] .col-unread .cell-button`;
  const unreadDots = () =>
    app.run(`return [...document.querySelectorAll('.row:not(.placeholder)')]
      .filter((row) => row.querySelector('.subject-line')?.textContent.endsWith(${JSON.stringify(SUBJECT)}))
      .filter((row) => row.querySelector('.unread-dot')).length`);
  const scrollTo = (index) =>
    app.run(`document.querySelector('.row[aria-rowindex="${index}"]').scrollIntoView({ block: 'center' })`);
  const clickExpander = async (index) => {
    await scrollTo(index);
    await clickOn(expander(index));
  };
  const clickDot = async (index) => {
    await scrollTo(index);
    await clickOn(dotOf(index));
  };
  await clickExpander(first.index);
  await waitUntil('both replies under the conversation again', async () => {
    const under = (await lunchRows()).filter((row) => row.index > first.index && row.index <= first.index + 2);
    return under.length === 2;
  });
  await clickDot(first.index + 1);
  await waitUntil('a reply to show unread', async () => (await unreadDots()) > 0);
  await clickExpander(first.index);
  await waitUntil('the replies to fold again', async () => (await rowCount()) === messages - 2);
  await waitUntil('the unread dot on the folded row', async () => (await unreadDots()) === 1);
  await clickDot(first.index);
  await waitUntil('the dot to go', async () => (await unreadDots()) === 0);
  await clickExpander(first.index);
  await waitUntil('the replies again', async () => (await rowCount()) === messages);
  await waitUntil('no reply left unread', async () => (await unreadDots()) === 0);
  await clickExpander(first.index);
  await waitUntil('the replies to fold a last time', async () => (await rowCount()) === messages - 2);

  // Delete the collapsed row: only its first message goes, and the two
  // replies stay one conversation of two.
  await app.run(`document.querySelector('.row[aria-rowindex="${first.index}"]').scrollIntoView({ block: 'center' })`);
  await clickOn(`.row[aria-rowindex="${first.index}"] .subject-line`);
  await textIs('.reader-subject', SUBJECT);
  await keyInList(DELETE);
  await textIs('.toast-text', 'Moved to Trash.');
  await waitUntil('one message fewer', async () => (await messageCount()) === messages - 1);
  await waitUntil('the replies still grouped', async () => (await rowCount()) === messages - 2);

  // Undo: three messages in one row again.
  await clickOn('.toast-button');
  await waitUntil('the message back', async () => (await messageCount()) === messages);
  await waitUntil('one row for all three', async () => (await rowCount()) === messages - 2);
  await waitUntil('the conversation row back', async () => (await conversationRow())?.expanded === 'false');
  console.log(JSON.stringify({ result: 'PASSED', messages, rows: messages - 2 }));
} finally {
  await app.close();
}
