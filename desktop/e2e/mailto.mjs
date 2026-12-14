// A mailto: link from another program, in the real app on mock data (task
// 6.6): a first start with a link opens a message filled from it; a second
// start in the same sandbox hands its link to the running app and exits 0
// (the message being written is asked about first); a hostile second start
// (a line break in a header, 40 KiB, a web address, a path) opens nothing and
// still exits 0; a second start with nothing only brings the window forward.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh mailto.mjs.
import { spawnSync } from 'node:child_process';
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);

const check = (what, ok, detail) => {
  if (!ok) throw new Error(`${what}: ${JSON.stringify(detail)}`);
};

// A second start must only ever reach this run's app: the sandbox's bus.
const sandbox = process.env.ALCEDO_E2E_SANDBOX ?? '';
const bus = process.env.DBUS_SESSION_BUS_ADDRESS ?? '';
check('inside the e2e sandbox', sandbox !== '' && bus.includes(sandbox), { sandbox, bus });

/** Start the binary a second time with `args`; its exit status. */
const secondStart = (args) => {
  const started = spawnSync(application, args, {
    env: process.env,
    timeout: 20_000,
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  check('the second start ended by itself', started.error === undefined && started.signal === null, {
    error: String(started.error),
    signal: started.signal,
  });
  return started.status;
};

const app = await openApp(application, ['mailto:ada@example.com?subject=Hello%20there&body=Hi%20Ada']);
try {
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const value = (script) => app.run(`return ${script}`);
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const composer = '.composer:not([hidden])';
  const chips = (field) =>
    value(`[...document.querySelectorAll('.recipient-field[data-field="${field}"] .recipient-chip-name')].map((chip) => chip.textContent)`);
  const subject = () =>
    value(`[...document.querySelectorAll('${composer} label')]
      .find((row) => row.querySelector('span').textContent === 'Subject')?.querySelector('input').value ?? null`);
  const questionShown = () => value(`document.querySelector('.dialog h2')?.textContent ?? ''`);

  // The first start's own link.
  await waitUntil('the link\'s message', async () => (await subject()) === 'Hello there', 30_000);
  check('To from the link', (await chips('to')).join('|') === 'ada@example.com', await chips('to'));

  // A second start with another link: handed over, the second process exits
  // 0, and the message being written is asked about first.
  check('the second start exits 0', secondStart(['mailto:bo@example.com?subject=Second']) === 0, 'status');
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons .destructive');
  await waitUntil('the second link\'s message', async () => (await subject()) === 'Second');
  check('To from the second link', (await chips('to')).join('|') === 'bo@example.com', await chips('to'));

  // Hostile second starts: each exits 0 and opens nothing. With the
  // composer gone first, a good link after them that opens with no question
  // shows none of them opened a message.
  await clickOn(`${composer} [aria-label="Discard Draft"]`);
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons .destructive');
  await waitUntil('the composer to close', () => value(`document.querySelector('.composer') === null`));
  const big = `mailto:eve@evil.example?body=${'a'.repeat(40 * 1024)}`;
  for (const args of [
    ['mailto:eve@evil.example?subject=Hi%0D%0ABcc:%20eve@evil.example'],
    ['mailto:eve@evil.example?subject=Hi\r\nBcc: eve@evil.example'],
    [big],
    ['https://evil.example/'],
    ['/etc/passwd', 'file:///etc/passwd'],
    [],
  ]) {
    check('a hostile second start exits 0', secondStart(args) === 0, args.map((arg) => arg.slice(0, 40)));
  }
  check('the last good link exits 0', secondStart(['mailto:cy@example.com?subject=Third']) === 0, 'status');
  await waitUntil('the good link\'s message', async () => (await subject()) === 'Third');
  check('no question: nothing before it opened a message', (await questionShown()) === '', await questionShown());
  check('To from the good link only', (await chips('to')).join('|') === 'cy@example.com', await chips('to'));
  console.log('mailto: first start, second start, hostile starts: ok');
} finally {
  await app.close();
}
