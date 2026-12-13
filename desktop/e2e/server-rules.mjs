// Server rules in the real app, on ALCEDO_MOCK=server-rules: Alice's server
// runs another mail program's filters. Open Rules: the banner, "Use server
// instead…" and the read-only "On the server" group show, and her own rules
// say nothing about where they run. "Use server instead…" asks "Replace server
// filters?" with Cancel focused; Cancel changes nothing (checked again after a
// switch off and on that the engine answered). Replace puts Alcedo's rules on
// the server: the banner says so, the button and the group go, and each row
// says where it runs ("Keep attachments" cannot run on the server).
// Run with ALCEDO_MOCK=server-rules ... run-e2e.sh server-rules.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ACCOUNT = '.account[aria-label="Alice Gmail"]';
const FOREIGN = 'This account already has server filters. Alcedo rules run on this computer.';
const ON_SERVER = 'These rules run on the server, including when Alcedo is closed.';
const USE_SERVER = 'Use server instead…';
const BEFORE = [
  'Subject contains invoice → Projects/Work',
  'Subject contains security alert → Star',
  'Has attachment → Projects/Home',
];
const AFTER = [
  'Subject contains invoice → Projects/Work · On the server',
  'Subject contains security alert → Star · On the server',
  'Has attachment → Projects/Home · On this computer',
];

const app = await openApp(application);
try {
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const read = (script) => app.run(script);
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const banner = () => read(`return document.querySelector('.rules-banner')?.textContent ?? null`);
  const useServer = () => read(`return document.querySelector('.rules-use-server')?.textContent ?? null`);
  const serverRows = () =>
    read(`return [...document.querySelectorAll('.rules-server .rule-row')].map((r) => [
      r.querySelector('.row-title').textContent, r.querySelector('.row-detail').textContent])`);
  const summaries = () =>
    read(`return [...document.querySelectorAll('.rules-list .rule-row .row-detail')].map((t) => t.textContent)`);
  const question = () => read(`return document.querySelector('#confirm-title')?.textContent ?? null`);
  const switchOf = (name) => `.rules-list .rule-row[aria-label="${name}"] .switch`;
  const switchIs = (name, on) =>
    waitUntil(`${name} switched ${on ? 'on' : 'off'}`, async () =>
      (await read(`return document.querySelector('${switchOf(name)}')?.getAttribute('aria-checked')`)) === String(on),
    );
  const showInbox = async () => {
    const button = `${ACCOUNT} .folder-button.kind-inbox`;
    await waitUntil('the folders', () => read(`return Boolean(document.querySelector('${button}'))`), 30_000);
    await waitUntil('the inbox', async () => {
      await read(`document.querySelector('${button}').scrollIntoView({ block: 'center' })`);
      await clickOn(button);
      await pause(200);
      return read(`return document.querySelector('${button}').getAttribute('aria-current') === 'true'`);
    });
  };
  const foreignShown = async (when) => {
    await waitUntil(`the foreign banner ${when}`, async () => (await banner()) === FOREIGN);
    if ((await useServer()) !== USE_SERVER) throw new Error(`${when}: no "${USE_SERVER}"`);
    const rows = await serverRows();
    const wanted = [
      ['Receipts', 'Subject contains receipt → Projects/Work'],
      ['Mailing lists', 'From contains lists. → Mark as read'],
      ['Old shop', 'From is news@shop.example → Trash'],
      ['Other server filters', '2 more filters Alcedo can’t display'],
    ];
    if (!same(rows, wanted)) throw new Error(`${when}: server rows ${JSON.stringify(rows)}`);
    const own = await summaries();
    if (!same(own, BEFORE)) throw new Error(`${when}: own rows ${JSON.stringify(own)}`);
  };
  const askToUseServer = async () => {
    await clickOn('.rules-use-server');
    await waitUntil('the question', async () => (await question()) === 'Replace server filters?');
  };

  await showInbox();
  const RULES_ITEM = '//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="Rules"]]';
  await clickOn('button[aria-label="Main Menu"]');
  await waitUntil('the main menu', () =>
    read(`return document.evaluate('${RULES_ITEM}', document, null, 9, null).singleNodeValue !== null`),
  );
  await app.click(await app.find('xpath', RULES_ITEM));
  await waitUntil('the rules dialog', () => read(`return Boolean(document.querySelector('.rules-dialog'))`));
  await waitUntil('Alice’s three rules', async () => (await summaries()).length === 3);
  await foreignShown('at first');

  // The question: GNOME's words, Cancel focused (Enter would cancel).
  await askToUseServer();
  const asked = await read(`
    const box = document.querySelector('[role="alertdialog"]');
    return {
      body: box.querySelector('#confirm-body').textContent,
      buttons: [...box.querySelectorAll('button')].map((b) => b.textContent),
      focused: document.activeElement?.textContent,
      replaceIsDestructive: [...box.querySelectorAll('button')].find((b) => b.textContent === 'Replace').classList.contains('destructive'),
    };`);
  const wantedQuestion = {
    body: 'Alcedo will turn on its own server rules. Existing server filters stay on the server but will not run.',
    buttons: ['Cancel', 'Replace'],
    focused: 'Cancel',
    replaceIsDestructive: true,
  };
  // WebDriver gives the object's keys in its own order: compare key by key.
  for (const key of Object.keys(wantedQuestion)) {
    if (!same(asked[key], wantedQuestion[key])) throw new Error(`question ${key}: ${JSON.stringify(asked)}`);
  }

  // Cancel changes nothing, also after a later change the engine answered.
  await app.click(await app.find('xpath', '//div[@role="alertdialog"]//button[.="Cancel"]'));
  await waitUntil('the question to go', async () => (await question()) === null);
  await clickOn(switchOf('Invoices'));
  await switchIs('Invoices', false);
  await clickOn(switchOf('Invoices'));
  await switchIs('Invoices', true);
  await pause(300);
  await foreignShown('after Cancel');

  // Replace: Alcedo's rules go on the server.
  await askToUseServer();
  await app.click(await app.find('xpath', '//div[@role="alertdialog"]//button[.="Replace"]'));
  await waitUntil('the server banner', async () => (await banner()) === ON_SERVER);
  await waitUntil('each row to say where it runs', async () => same(await summaries(), AFTER));
  if ((await useServer()) !== null) throw new Error('"Use server instead…" still shown');
  if ((await serverRows()).length !== 0) throw new Error('the server group is still shown');
  if ((await question()) !== null) throw new Error('a question is still asked');
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
