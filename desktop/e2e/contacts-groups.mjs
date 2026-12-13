// Groups, select mode, Unapproved and Blocked in the Contacts pane (5.10) on
// the demo data: Unapproved's row switches the filter; add a group, refuse the
// name "Unapproved", rename it; delete it (Cancel first) and the contacts
// stay; promote Bob; the Blocked filter; select three contacts and delete
// them (Cancel first); Escape leaves select mode. Run with
// ALCEDO_MOCK=1 ... run-e2e.sh contacts-groups.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
// WebDriver key codes.
const BACKSPACE = '\uE003';
const ESCAPE = '\uE00C';

const app = await openApp(application);
const failures = [];
try {
  const run = (code) => app.run(code);
  const element = (selector) => app.find('css selector', selector);
  const button = (text) => app.find('xpath', `//button[normalize-space()='${text}']`);
  const clickButton = async (text) => app.click(await button(text));
  /** A button of the open question (the header's Cancel is another one). */
  const answer = async (text) =>
    app.click(await app.find('xpath', `//div[contains(@class, 'dialog-buttons')]//button[normalize-space()='${text}']`));
  const rows = () =>
    run(`return [...document.querySelectorAll('.contacts-list .contact-row .row-title')].map((title) => title.textContent)`);
  const rowsAre = (what, wanted) =>
    waitUntil(`${what}: ${wanted.join(' | ')}`, async () => JSON.stringify(await rows()) === JSON.stringify(wanted));
  const groups = () =>
    run(`return [...document.querySelectorAll('.contacts-groups .action-row')].map((row) =>
      row.querySelector('.row-title').textContent + ' (' + row.querySelector('.row-detail').textContent + ')')`);
  const groupsAre = (what, wanted) =>
    waitUntil(`${what}: ${wanted.join(' | ')}`, async () => JSON.stringify(await groups()) === JSON.stringify(wanted));
  const toastSays = (text) =>
    waitUntil(`the toast "${text}"`, () =>
      run(`return [...document.querySelectorAll('.toast-text')].some((toast) => toast.textContent === ${JSON.stringify(text)})`),
    );
  const title = () => run(`return document.querySelector('.contacts-header h2')?.textContent`);
  const titleIs = (text) => waitUntil(`the title "${text}"`, async () => (await title()) === text);
  const listOpen = () => waitUntil('the list', () => run(`return document.querySelector('.contacts-search input') !== null`));
  const groupName = () => element('.group-editor .entry-row input');
  const saveEnabled = (wanted) =>
    waitUntil(wanted ? 'Save on' : 'Save off', async () =>
      (await run(`return document.querySelector('.group-editor button[type="submit"]').disabled`)) === !wanted,
    );
  const questionIs = (text) => waitUntil(`the question "${text}"`, () => run(`return document.querySelector('.dialog h2')?.textContent === ${JSON.stringify(text)}`));
  const questionGone = () => waitUntil('the question to close', () => run(`return document.querySelector('.dialog') === null`));
  const chooseShow = async (label) => {
    await app.click(await element('.contacts-pane .choice-button'));
    await app.click(await app.find('xpath', `//ul[@role='listbox']//button[normalize-space()='${label}']`));
  };
  const everyone = ['Alice', 'Bob', 'Carol', 'Daily Deals'];

  await waitUntil(
    'the newsletter',
    () => run(`return (document.querySelector('.reader-subject')?.textContent ?? '').startsWith('Spring sale')`),
    30_000,
  );
  await app.click(await element('.rail button[aria-label="Contacts"]'));
  await waitUntil('the pane', () => run(`return document.querySelector('.contacts-pane h2')?.textContent === 'Contacts'`));
  await rowsAre('the demo book', everyone);
  await groupsAre('the groups', ['Unapproved (1 member)', 'Family (2 members)']);

  // The Unapproved row is a filter, not an editor.
  await app.click(await app.find('xpath', "//button[contains(@class, 'action-row')][.//span[normalize-space()='Unapproved']]"));
  await rowsAre('only Unapproved', ['Bob']);
  if ((await run(`return document.querySelector('.group-editor') !== null`)) === true) failures.push('the Unapproved row opened an editor');
  await chooseShow('All');
  await rowsAre('all again', everyone);

  // Add a group. "Unapproved" is refused, with the reason on the editor.
  await clickButton('Add group');
  await waitUntil('the group editor', () => run(`return document.querySelector('.group-editor') !== null`));
  await saveEnabled(false);
  await app.type(await groupName(), 'unapproved');
  await waitUntil('the refusal', () =>
    run(`return document.querySelector('.contact-editor-message')?.textContent === 'Cannot use the name Unapproved'`),
  );
  await saveEnabled(false);
  // A taken name is refused too; the group may then be named properly.
  await app.type(await groupName(), BACKSPACE.repeat(10));
  await app.type(await groupName(), 'family');
  await waitUntil('the taken name', () =>
    run(`return document.querySelector('.contact-editor-message')?.textContent === 'A group with this name already exists'`),
  );
  await app.type(await groupName(), BACKSPACE.repeat(6));
  await app.type(await groupName(), 'Friends');
  await saveEnabled(true);
  if ((await run(`return document.querySelector('.contact-editor-message') !== null`)) === true) failures.push('a reason stayed for a good name');
  await clickButton('Save');
  await toastSays('Group saved');
  await waitUntil('Delete group in the editor', () => run(`return document.querySelector('.contact-delete-row') !== null`));

  // Rename it.
  await app.type(await groupName(), BACKSPACE.repeat(7));
  await app.type(await groupName(), 'Pals');
  await saveEnabled(true);
  await clickButton('Save');
  await waitUntil('the new name stored', async () => (await run(`return document.querySelector('.group-editor .entry-row input').value`)) === 'Pals');
  await app.click(await element('.contacts-header button[aria-label="Back"]'));
  await listOpen();
  await groupsAre('with Pals', ['Unapproved (1 member)', 'Family (2 members)', 'Pals (0 members)']);

  // Delete it: Cancel first; the contacts stay.
  await app.click(await app.find('xpath', "//button[contains(@class, 'action-row')][.//span[normalize-space()='Pals']]"));
  await waitUntil('the group editor', () => run(`return document.querySelector('.group-editor') !== null`));
  await clickButton('Delete group');
  await questionIs('Delete group?');
  if ((await run(`return document.querySelector('#confirm-body')?.textContent`)) !== 'Contacts are not deleted.') failures.push('the group question had other words');
  await answer('Cancel');
  await questionGone();
  if ((await run(`return document.querySelector('.group-editor') !== null`)) !== true) failures.push('Cancel closed the editor');
  await clickButton('Delete group');
  await questionIs('Delete group?');
  await answer('Delete');
  await toastSays('Group deleted');
  await listOpen();
  await groupsAre('without Pals', ['Unapproved (1 member)', 'Family (2 members)']);
  await rowsAre('the contacts stay', everyone);

  // Promote Bob from his editor.
  await app.click(await app.find('xpath', "//button[contains(@class, 'contact-open')][.//span[normalize-space()='Bob']]"));
  await waitUntil('Save to contacts', () =>
    run(`return [...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Save to contacts')`),
  );
  await clickButton('Save to contacts');
  await toastSays('Contact saved');
  await waitUntil('the button gone', () =>
    run(`return ![...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Save to contacts')`),
  );
  await app.click(await element('.contacts-header button[aria-label="Back"]'));
  await listOpen();
  await chooseShow('Unapproved');
  await waitUntil('nobody Unapproved', () => run(`return document.querySelectorAll('.contacts-list .contact-row').length === 0`));
  await groupsAre('Unapproved is empty', ['Unapproved (0 members)', 'Family (2 members)']);

  // Blocked contacts are shown, with their word.
  await chooseShow('Blocked');
  await rowsAre('only Blocked', ['Daily Deals']);
  const detail = await run(`return document.querySelector('.contacts-list .contact-row .row-detail').textContent`);
  if (detail !== 'Blocked, deals@offers.example') failures.push(`the blocked row said ${detail}`);
  await chooseShow('All');
  await rowsAre('all again', everyone);

  // Select three and delete them: Cancel first.
  await clickButton('Select');
  await titleIs('0 selected');
  if ((await run(`return document.querySelectorAll('.contact-delete').length`)) !== 0) failures.push('trash buttons in select mode');
  for (const name of ['Alice', 'Bob', 'Carol']) {
    await app.click(await app.find('xpath', `//button[contains(@class, 'contact-open')][.//span[normalize-space()='${name}']]`));
  }
  await titleIs('3 selected');
  await app.click(await element('.contacts-selection-bar button[aria-label="Delete"]'));
  await questionIs('Delete 3 contacts?');
  await answer('Cancel');
  await questionGone();
  await rowsAre('after Cancel', everyone);
  await titleIs('3 selected');
  await app.click(await element('.contacts-selection-bar button[aria-label="Delete"]'));
  await questionIs('Delete 3 contacts?');
  await answer('Delete');
  await rowsAre('after Delete', ['Daily Deals']);
  await toastSays('3 contacts deleted');
  await titleIs('0 selected');
  // Escape leaves select mode.
  await app.type(await element('.contacts-selection-bar button.contacts-select-all'), ESCAPE);
  await titleIs('Contacts');
  if ((await run(`return document.querySelector('.contacts-selection-bar') !== null`)) === true) failures.push('the bar stayed after Escape');
  await pause(200);
} catch (error) {
  failures.push(String(error?.stack ?? error));
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log(JSON.stringify({ result: 'PASSED' }));
