// Message rules in the real app, on mock data: open Rules from the main menu;
// switch a demo rule off and on; move one up, then drag one onto another
// (WebDriver cannot carry a drag to its drop, so the drag events are made in
// the page, as move.mjs does); delete with Cancel, then Delete; run the rules
// on Alice's Inbox: the demo's invoice leaves the list, and the engine's
// "Ran rules" line is in the activity log. Run with ALCEDO_MOCK=1 ... run-e2e.sh rules.mjs.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ENTER = '\uE007';
const ARROW_DOWN = '\uE015';
const ACCOUNT = '.account[aria-label="Alice Gmail"]';
const INVOICE = 'Invoice #1042 attached';
// An activity title names the account first.
const RAN = 'alice@gmail.com · Ran rules: 2 messages updated.';

// The reader beside the list, at the GNOME captures' size: the list then has the
// height to draw every row of Alice's Inbox (the invoice is below the HTML samples).
const configDir = process.env.ALCEDO_DESKTOP_CONFIG_DIR;
if (!configDir) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
mkdirSync(configDir, { recursive: true });
writeFileSync(
  join(configDir, 'settings-mock.json'),
  JSON.stringify({ reading_pane: 'right', folder_pane_accounts: 'stacked', window_width: 1600, window_height: 900 }),
);

const app = await openApp(application);
try {
  await app.request('POST', '/window/rect', { width: 1600, height: 900 });
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const names = () =>
    app.run(`return [...document.querySelectorAll('.rule-row .row-title')].map((t) => t.textContent)`);
  const namesAre = (wanted) =>
    waitUntil(`the rules ${wanted.join(', ')}`, async () => JSON.stringify(await names()) === JSON.stringify(wanted));
  const rule = (name) => `.rule-row[aria-label="${name}"]`;
  const switchOf = (name) => `${rule(name)} .switch`;
  const switchIs = (name, on) =>
    waitUntil(`${name} switched ${on ? 'on' : 'off'}`, async () =>
      (await app.run(`return document.querySelector('${switchOf(name)}')?.getAttribute('aria-checked')`)) === String(on),
    );
  const tool = (label) => `.rules-tool[aria-label="${label}"]`;
  const listed = (subject) =>
    app.run(`return [...document.querySelectorAll('.subject-line')].some((s) => s.textContent === ${JSON.stringify(subject)})`);
  const showInbox = async () => {
    const button = `${ACCOUNT} .folder-button.kind-inbox`;
    await waitUntil('the folders', () => app.run(`return Boolean(document.querySelector('${button}'))`), 30_000);
    // At start-up the window can still be settling, which undoes the scroll and
    // sends the click elsewhere; choosing a folder twice does no harm.
    await waitUntil('the inbox', async () => {
      await app.run(`document.querySelector('${button}').scrollIntoView({ block: 'center' })`);
      await clickOn(button);
      await pause(200);
      return app.run(`return document.querySelector('${button}').getAttribute('aria-current') === 'true'`);
    });
  };

  await showInbox();
  await waitUntil('the invoice in the list', () => listed(INVOICE), 30_000);

  // Open Rules from the main menu: Alice's three demo rules.
  const RULES_ITEM = '//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="Rules"]]';
  await clickOn('button[aria-label="Main Menu"]');
  await waitUntil('the main menu', () =>
    app.run(`return document.evaluate('${RULES_ITEM}', document, null, 9, null).singleNodeValue !== null`),
  );
  await app.click(await app.find('xpath', RULES_ITEM));
  await waitUntil('the rules dialog', () => app.run(`return Boolean(document.querySelector('.rules-dialog'))`));
  await namesAre(['Invoices', 'Security alerts', 'Keep attachments']);
  await switchIs('Keep attachments', false);

  // Switch a rule off and on: each change is saved and stays.
  await clickOn(switchOf('Security alerts'));
  await switchIs('Security alerts', false);
  await clickOn(switchOf('Security alerts'));
  await switchIs('Security alerts', true);

  // Move Up: the selected rule goes one place up.
  await clickOn(`${rule('Security alerts')} .row-text`);
  await clickOn(tool('Move Up'));
  await namesAre(['Security alerts', 'Invoices', 'Keep attachments']);

  // Drag "Keep attachments" by its handle onto the first row.
  const dropped = await app.run(`
    const data = new DataTransfer();
    const fire = (target, type) => {
      const event = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data });
      return !target.dispatchEvent(event);
    };
    const handle = document.querySelector('${rule('Keep attachments')} .rule-handle');
    const onto = document.querySelector('${rule('Security alerts')}');
    fire(handle, 'dragstart');
    const taken = fire(onto, 'dragover');
    fire(onto, 'drop');
    fire(handle, 'dragend');
    return taken;`);
  if (!dropped) throw new Error('the row did not take the drag');
  await namesAre(['Keep attachments', 'Security alerts', 'Invoices']);

  const askToDelete = async (name) => {
    await clickOn(`${rule(name)} .row-text`);
    await clickOn(tool('Delete Rule'));
    await waitUntil('the question', async () =>
      (await app.run(`return document.querySelector('#confirm-title')?.textContent`)) === 'Delete rule?',
    );
  };

  // Delete asks first; Cancel keeps the rule.
  await askToDelete('Keep attachments');
  await app.click(await app.find('xpath', '//div[@role="alertdialog"]//button[.="Cancel"]'));
  await waitUntil('the question to go', async () => !(await app.run(`return Boolean(document.querySelector('#confirm-title'))`)));
  // Still there after a later change that the engine answered.
  await clickOn(switchOf('Invoices'));
  await switchIs('Invoices', false);
  await clickOn(switchOf('Invoices'));
  await switchIs('Invoices', true);
  await namesAre(['Keep attachments', 'Security alerts', 'Invoices']);

  // Delete for real.
  await askToDelete('Keep attachments');
  await app.click(await app.find('xpath', '//div[@role="alertdialog"]//button[.="Delete"]'));
  await namesAre(['Security alerts', 'Invoices']);

  // Run on Alice's Inbox.
  await clickOn(tool('Run Rules'));
  await waitUntil('the run picker', async () => (await app.run(`return document.querySelector('.picker h2')?.textContent`)) === 'Run Rules');
  const filter = await element('.picker-filter');
  await app.type(filter, 'inbox');
  await waitUntil('one folder left', () => app.run(`return document.querySelectorAll('.picker-row').length === 1`));
  await app.type(filter, `${ARROW_DOWN}${ENTER}`);
  await waitUntil('the invoice to leave the list', async () => !(await listed(INVOICE)));
  // The dialog stays open and usable.
  await namesAre(['Security alerts', 'Invoices']);
  // The engine's "Ran rules" line is replaced at once by the next status, so
  // it is read from the activity log.
  await clickOn('.rules-dialog .dialog-header .pill');
  await waitUntil('the rules dialog to close', async () => !(await app.run(`return Boolean(document.querySelector('.rules-dialog'))`)));
  await clickOn('.status-activity');
  const ran = () =>
    app.run(`return [...document.querySelectorAll('.activity-row-title')].map((t) => t.textContent).filter((t) => t.includes('Ran rules'))`);
  await waitUntil('the run in the activity log', async () => (await ran()).length > 0);
  const lines = await ran();
  if (JSON.stringify(lines) !== JSON.stringify([RAN])) throw new Error(`activity log: ${JSON.stringify(lines)}`);
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
