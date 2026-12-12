// To, Cc and Bcc on mock data (and the picker): a mail link in a mail opens a composer with its
// address, a suggestion is picked from the list, a pasted list becomes one chip
// each, a chip is removed or taken back for editing, and a bad address is
// marked without stopping anything. Run with ALCEDO_MOCK=1 ... run-e2e.sh recipients.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
// WebDriver key codes.
const ARROW_DOWN = '\uE015';
const ENTER = '\uE007';

const app = await openApp(application);
const failures = [];
try {
  const run = (code) => app.run(code);
  const element = (selector) => app.find('css selector', selector);
  const toBox = () => element('.composer input[aria-label="To"]');
  /** The chips of To, as `label` (or `label!` for one marked as not an address). */
  const chips = () =>
    run(`return [...document.querySelectorAll('.composer .recipient-field[data-field="to"] .recipient-chip')]
      .map((chip) => chip.querySelector('.recipient-chip-name').textContent + (chip.classList.contains('is-invalid') ? '!' : ''))`);
  const chipsAre = (what, wanted) =>
    waitUntil(`${what}: ${wanted.join(' | ')}`, async () => JSON.stringify(await chips()) === JSON.stringify(wanted));
  const boxValue = () => run(`return document.querySelector('.composer input[aria-label="To"]').value`);

  // A mail link in a mail starts a message to its address (the address only).
  await waitUntil(
    'the newsletter',
    () =>
      run(`const s = document.querySelector('.reader-subject')?.textContent ?? '';
           return Boolean(document.querySelector('iframe.mail-frame')) && s.startsWith('Spring sale');`),
    30_000,
  );
  await pause(1500);
  await run(`document.querySelector('iframe.mail-frame').scrollIntoView({ block: 'end' })`);
  const frame = await element('iframe.mail-frame');
  await app.request('POST', '/frame', { id: { 'element-6066-11e4-a52e-4f735466cecf': frame } });
  await app.click(await app.find('xpath', "//a[normalize-space()='Write to support']"));
  await app.request('POST', '/frame', { id: null });
  await waitUntil('the composer', () => run(`return Boolean(document.querySelector('.composer:not([hidden])'))`));
  await chipsAre('the mail link', ['support@newsletter.invalid']);
  if ((await run(`return document.querySelector('.dialog') !== null`)) === true) failures.push('an honest mail link asked');
  await waitUntil('the keyboard in To', () => run(`return document.activeElement?.getAttribute('aria-label') === 'To'`));

  // "sa" is not in the desktop's demo address book (see mock_extra_contacts);
  // "ca" gives Carol. Arrow down, Enter.
  await app.type(await toBox(), 'ca');
  await waitUntil('the suggestions', () => run(`return document.querySelectorAll('.recipient-suggestions li').length > 0`));
  const offered = await run(`return [...document.querySelectorAll('.recipient-suggestions li')].map((li) => li.textContent)`);
  if (offered[0] !== 'Carol <carol@example.com>') failures.push(`the first suggestion was ${JSON.stringify(offered)}`);
  await app.type(await toBox(), ARROW_DOWN);
  await app.type(await toBox(), ENTER);
  await chipsAre('after picking the first suggestion', ['support@newsletter.invalid', 'Carol']);
  await waitUntil('the box to empty', async () => (await boxValue()) === '');

  // A pasted list: three addresses, one with a name, cut at comma and semicolon.
  await run(`const input = document.querySelector('.composer input[aria-label="To"]');
    const clipboardData = new DataTransfer();
    clipboardData.setData('text', 'a@x.org, "B" <b@y.org>; c@z.org');
    input.focus();
    input.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));`);
  await chipsAre('after the paste', ['support@newsletter.invalid', 'Carol', 'a@x.org', 'B', 'c@z.org']);

  // Remove one by its button.
  await app.click(await element('.composer button[aria-label="Remove B"]'));
  await chipsAre('after removing B', ['support@newsletter.invalid', 'Carol', 'a@x.org', 'c@z.org']);

  // A bad address is marked, and the rest goes on.
  await app.type(await toBox(), 'nobody,');
  await chipsAre('with a bad address', ['support@newsletter.invalid', 'Carol', 'a@x.org', 'c@z.org', 'nobody!']);

  // The picker: tick Alice on the Contacts tab and add her; she lands last.
  await app.click(await element('.composer .recipient-field[data-field="to"] button[aria-label="Choose recipients"]'));
  await waitUntil('the picker', () => run(`return document.querySelectorAll('.dialog.picker [role="option"]').length > 0`));
  await app.click(await app.find('xpath', "//*[@role='tab'][normalize-space()='Contacts']"));
  await waitUntil('the contacts tab', () =>
    run(`return [...document.querySelectorAll('.dialog.picker [role="option"]')].some((row) => row.textContent.startsWith('Alice'))`),
  );
  await app.click(await app.find('xpath', "//*[@role='option'][starts-with(normalize-space(), 'Alice')]"));
  await app.click(await app.find('xpath', "//button[normalize-space()='Add (1)']"));
  await waitUntil('the picker to close', () => run(`return document.querySelector('.dialog.picker') === null`));
  await chipsAre('after the picker', ['support@newsletter.invalid', 'Carol', 'a@x.org', 'c@z.org', 'nobody!', 'Alice']);

  // A chip is taken back into the box to be changed.
  await app.run(`document.querySelector('.composer button[aria-label="a@x.org, recipient"]')
    .dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  await chipsAre('with a chip taken back', ['support@newsletter.invalid', 'Carol', 'c@z.org', 'nobody!', 'Alice']);
  await waitUntil('its text in the box', async () => (await boxValue()) === 'a@x.org');

  // Reload: the chips and the box are Rust's.
  await app.type(await toBox(), '.uk');
  await pause(500);
  await app.run('location.reload()');
  await pause(500);
  await waitUntil('the composer after a reload', () => run(`return Boolean(document.querySelector('.composer:not([hidden])'))`));
  await chipsAre('after a reload', ['support@newsletter.invalid', 'Carol', 'c@z.org', 'nobody!', 'Alice']);
  await waitUntil('the box after a reload', async () => (await boxValue()) === 'a@x.org.uk');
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
