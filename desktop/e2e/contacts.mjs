// The Contacts pane on the demo data (5.9): open it from the rail, search,
// show only Unapproved, add a contact and edit it, a duplicate address is
// refused with a message, delete with Cancel then Delete; then add the
// newsletter's sender from the reader's popover and find it in To's
// suggestions. Run with ALCEDO_MOCK=1 ... run-e2e.sh contacts.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
// WebDriver key codes.
const BACKSPACE = '';

const app = await openApp(application);
const failures = [];
try {
  const run = (code) => app.run(code);
  const element = (selector) => app.find('css selector', selector);
  const button = (text) => app.find('xpath', `//button[normalize-space()='${text}']`);
  const clickButton = async (text) => app.click(await button(text));
  /** The list's rows, by title, as drawn. */
  const rows = () =>
    run(`return [...document.querySelectorAll('.contacts-list .contact-row .row-title')].map((title) => title.textContent)`);
  const rowsAre = (what, wanted) =>
    waitUntil(`${what}: ${wanted.join(' | ')}`, async () => JSON.stringify(await rows()) === JSON.stringify(wanted));
  const toastSays = (text) =>
    waitUntil(`the toast "${text}"`, () =>
      run(`return [...document.querySelectorAll('.toast-text')].some((toast) => toast.textContent === ${JSON.stringify(text)})`),
    );
  /** The editor's field under the title `label`. */
  const fieldPath = (label) =>
    `//form[contains(@class, 'contact-editor')]//label[span[normalize-space()='${label}']]//input`;
  const field = (label) => app.find('xpath', fieldPath(label));
  const fieldValue = (label) =>
    run(`return document.evaluate("${fieldPath(label)}", document, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null)
      .singleNodeValue.value`);
  const editorOpen = () => waitUntil('the editor', () => run(`return document.querySelector('.contact-editor') !== null`));
  const listOpen = () => waitUntil('the list', () => run(`return document.querySelector('.contacts-search input') !== null`));

  await waitUntil(
    'the newsletter',
    () => run(`return (document.querySelector('.reader-subject')?.textContent ?? '').startsWith('Spring sale')`),
    30_000,
  );

  // Open from the rail: the pane covers the mail and the folders.
  await app.click(await element('.rail button[aria-label="Contacts"]'));
  await waitUntil('the pane', () => run(`return document.querySelector('.contacts-pane h2')?.textContent === 'Contacts'`));
  if ((await run(`return document.querySelector('.folder-pane').offsetParent === null`)) !== true) {
    failures.push('the folder pane stayed in sight');
  }
  await rowsAre('the demo book', ['Alice', 'Bob', 'Carol', 'Daily Deals']);

  // Search: by any part of the name or the address.
  const search = await element('.contacts-search input');
  await app.type(search, 'car');
  await rowsAre('searching "car"', ['Carol']);
  await app.type(search, 'xyz');
  await waitUntil('the empty text', () =>
    run(`return document.querySelector('.contacts-pane .prefs-group-detail')?.textContent === 'No matching contacts'`),
  );
  await app.type(search, BACKSPACE.repeat(6));
  await rowsAre('with the search cleared', ['Alice', 'Bob', 'Carol', 'Daily Deals']);

  // Show: Unapproved, then All again.
  await app.click(await element('.contacts-pane .choice-button'));
  await app.click(await app.find('xpath', "//ul[@role='listbox']//button[normalize-space()='Unapproved']"));
  await rowsAre('only Unapproved', ['Bob']);
  await app.click(await element('.contacts-pane .choice-button'));
  await app.click(await app.find('xpath', "//ul[@role='listbox']//button[normalize-space()='All']"));
  await rowsAre('all again', ['Alice', 'Bob', 'Carol', 'Daily Deals']);

  // Add a contact; Save stays off until the address parses.
  await clickButton('Add contact');
  await editorOpen();
  await app.type(await field('Name'), 'Erin Example');
  await app.type(await field('Email'), 'erin@');
  await pause(300);
  if ((await run(`return document.querySelector('.contact-editor button[type="submit"]').disabled`)) !== true) {
    failures.push('Save was on for a bad address');
  }
  await app.type(await field('Email'), 'example.net');
  await waitUntil('Save on', () => run(`return document.querySelector('.contact-editor button[type="submit"]').disabled === false`));
  await clickButton('Save');
  await toastSays('Contact saved');
  // The editor stays, now on the stored contact: Delete is offered.
  await waitUntil('Delete in the editor', () => run(`return document.querySelector('.contact-delete-row') !== null`));

  // Edit it: a nickname, saved.
  await app.type(await field('Nickname'), 'Ez');
  await waitUntil('Save on again', () =>
    run(`return document.querySelector('.contact-editor button[type="submit"]').disabled === false`),
  );
  await clickButton('Save');
  await waitUntil('Save off once stored', () =>
    run(`return document.querySelector('.contact-editor button[type="submit"]').disabled === true`),
  );
  if ((await fieldValue('Nickname')) !== 'Ez') failures.push(`the nickname after Save was ${await fieldValue('Nickname')}`);
  await app.click(await element('.contacts-header button[aria-label="Back"]'));
  await listOpen();
  await rowsAre('with Erin', ['Alice', 'Bob', 'Carol', 'Daily Deals', 'Erin Example']);

  // A second contact with Alice's address is refused, with a message.
  await clickButton('Add contact');
  await editorOpen();
  await app.type(await field('Name'), 'Alice Again');
  await app.type(await field('Email'), 'ALICE@example.com');
  await waitUntil('Save on', () => run(`return document.querySelector('.contact-editor button[type="submit"]').disabled === false`));
  await clickButton('Save');
  await waitUntil('the refusal', () =>
    run(`return document.querySelector('.contact-editor-message')?.textContent === 'Already in contacts'`),
  );
  await app.click(await element('.contacts-header button[aria-label="Back"]'));
  await listOpen();
  await rowsAre('nothing added', ['Alice', 'Bob', 'Carol', 'Daily Deals', 'Erin Example']);

  // Delete: Cancel keeps Erin, Delete removes her.
  await app.click(await element('.contacts-list button[aria-label="Delete contact: Erin Example"]'));
  await waitUntil('the question', () => run(`return document.querySelector('.dialog h2')?.textContent === 'Delete contact?'`));
  await clickButton('Cancel');
  await waitUntil('the question to close', () => run(`return document.querySelector('.dialog') === null`));
  await rowsAre('after Cancel', ['Alice', 'Bob', 'Carol', 'Daily Deals', 'Erin Example']);
  await app.click(await element('.contacts-list button[aria-label="Delete contact: Erin Example"]'));
  await waitUntil('the question', () => run(`return document.querySelector('.dialog h2')?.textContent === 'Delete contact?'`));
  await clickButton('Delete');
  await rowsAre('after Delete', ['Alice', 'Bob', 'Carol', 'Daily Deals']);
  await toastSays('Contact deleted');

  // Back to the mail, from the rail.
  await app.click(await element('.rail button[aria-label="Mail"]'));
  await waitUntil('the mail', () => run(`return document.querySelector('.contacts-pane') === null`));

  // The newsletter's sender, from its chip: Add to Contacts, then Add.
  await app.click(await app.find('xpath', "//button[contains(@class, 'address-chip')][normalize-space()='Northwind Deals']"));
  await waitUntil('the popover', () => run(`return document.querySelector('.sender-popover h3')?.textContent === 'Northwind Deals'`));
  await clickButton('Add to Contacts');
  await waitUntil('the add dialog', () => run(`return document.querySelector('.add-sender-dialog') !== null`));
  const name = await run(`return document.querySelector('.add-sender-dialog input').value`);
  if (name !== 'Northwind Deals') failures.push(`the dialog's name was ${name}`);
  await clickButton('Add');
  await waitUntil('the dialog to close', () => run(`return document.querySelector('.add-sender-dialog') === null`));
  await toastSays('Contact saved');

  // A new message offers it in To.
  await app.click(await element('.rail button[aria-label="Compose"]'));
  await waitUntil('the composer', () => run(`return Boolean(document.querySelector('.composer:not([hidden])'))`));
  await waitUntil('the keyboard in To', () => run(`return document.activeElement?.getAttribute('aria-label') === 'To'`));
  await app.type(await element('.composer input[aria-label="To"]'), 'north');
  await waitUntil('the suggestion', () =>
    run(`return [...document.querySelectorAll('.recipient-suggestions li')]
      .some((li) => li.textContent === 'Northwind Deals <deals@newsletter.invalid>')`),
  );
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
