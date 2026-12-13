// The rule editor in the real app, on mock data: open Rules from the main
// menu and add a rule with two conditions and a move (Save stays off, with
// Rust's reason, until the rule is valid; Enter while it is not shows the
// reason); move it up and edit it (it keeps its place); then make a rule from
// a message (main menu → Message → Create Rule…) with "also apply" on: the
// message leaves the list. Run with ALCEDO_MOCK=1 ... run-e2e.sh rule-editor.mjs.
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ENTER = '';
const ARROW_DOWN = '';
const ACCOUNT = '.account[aria-label="Alice Gmail"]';
const SALE = 'Spring sale: 40% off everything';

const app = await openApp(application);
try {
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const exists = (selector) => app.run(`return Boolean(document.querySelector(${JSON.stringify(selector)}))`);
  const text = (selector) => app.run(`return document.querySelector(${JSON.stringify(selector)})?.textContent ?? null`);
  const names = () =>
    app.run(`return [...document.querySelectorAll('.rule-row .row-title')].map((t) => t.textContent)`);
  const namesAre = (wanted) =>
    waitUntil(`the rules ${wanted.join(', ')}`, async () => JSON.stringify(await names()) === JSON.stringify(wanted));
  const rule = (name) => `.rule-row[aria-label="${name}"]`;
  const tool = (label) => `.rules-tool[aria-label="${label}"]`;
  const listed = (subject) =>
    app.run(`return [...document.querySelectorAll('.subject-line')].some((s) => s.textContent === ${JSON.stringify(subject)})`);
  const editorTitle = () => text('#rule-editor-title');
  // Save is off, and its tooltip is Rust's reason.
  const saveOffBecause = (reason) =>
    waitUntil(`Save off: ${reason}`, () =>
      app.run(`const save = document.querySelector('.rule-save');
        return save?.disabled === true && save.title === ${JSON.stringify(reason)};`),
    );
  const saveOn = () =>
    waitUntil('Save on', () => app.run(`return document.querySelector('.rule-save')?.disabled === false`));
  // A drop-down's choice, as a click on the option; done once Rust shows it.
  const choose = async (selector, value) => {
    await clickOn(selector);
    await clickOn(`${selector} option[value="${value}"]`);
    await waitUntil(`${selector} at ${value}`, () =>
      app.run(`return document.querySelector(${JSON.stringify(selector)})?.value === ${JSON.stringify(value)}`),
    );
  };
  const pickFolder = async (button, filterText) => {
    await clickOn(button);
    await waitUntil('the folder picker', async () => (await text('.picker h2')) === 'Move to Folder');
    const filter = await element('.picker-filter');
    await app.type(filter, filterText);
    await waitUntil('one folder left', () => app.run(`return document.querySelectorAll('.picker-row').length === 1`));
    await app.type(filter, `${ARROW_DOWN}${ENTER}`);
    await waitUntil('the picker to close', async () => !(await exists('.picker')));
  };
  const openMainMenuItem = async (labels) => {
    await clickOn('button[aria-label="Main Menu"]');
    for (const label of labels) {
      const item = `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
      await waitUntil(`the menu item ${label}`, () =>
        app.run(`return document.evaluate('${item}', document, null, 9, null).singleNodeValue !== null`),
      );
      await app.click(await app.find('xpath', item));
    }
  };

  const inbox = `${ACCOUNT} .folder-button.kind-inbox`;
  await waitUntil('the folders', () => exists(inbox), 30_000);
  // At start-up the window can still be settling; choosing a folder twice does no harm.
  await waitUntil('the inbox', async () => {
    await app.run(`document.querySelector('${inbox}').scrollIntoView({ block: 'center' })`);
    await clickOn(inbox);
    await pause(200);
    return app.run(`return document.querySelector('${inbox}').getAttribute('aria-current') === 'true'`);
  });
  await waitUntil('the sale in the list', () => listed(SALE), 30_000);

  // 1. Rules → Add Rule: a blank new rule, Save off until it is valid.
  await openMainMenuItem(['Rules']);
  await namesAre(['Invoices', 'Security alerts', 'Keep attachments']);
  await clickOn(tool('Add Rule'));
  await waitUntil('the editor', async () => (await editorTitle()) === 'New Rule');
  await saveOffBecause('Enter a name.');
  const name = await element('.rule-editor .entry-row input');
  await app.type(name, 'Newsletters');
  await saveOffBecause('Add a condition.');
  // Enter while the rule is not valid: Rust checks again and says why.
  await app.type(name, ENTER);
  await waitUntil('the reason in the editor', async () => (await text('.rule-editor .dialog-toast')) === 'Add a condition.');
  await app.type(await element('.rule-editor .rule-value'), 'newsletter@example.com');
  await saveOffBecause('Choose a folder.');
  // A second condition: Subject starts with "Weekly"; any of them matches.
  await clickOn('.rule-editor button[aria-label="Add Condition"]');
  await waitUntil('two conditions', () => app.run(`return document.querySelectorAll('.rule-editor .rule-field').length === 2`));
  await choose('section.rule-clauses:first-of-type .rule-clause + .rule-clause .rule-field', 'subject');
  await choose('section.rule-clauses:first-of-type .rule-clause + .rule-clause .rule-op', 'starts_with');
  await app.type(await element('section.rule-clauses:first-of-type .rule-clause + .rule-clause .rule-value'), 'Weekly');
  await saveOffBecause('Choose a folder.');
  await clickOn('.rule-editor .choice-button');
  await clickOn('.choice-popover li:nth-child(2) button');
  await waitUntil('Match: any', async () => (await text('.rule-editor .choice-value')) === 'Any condition');
  // The move's folder, through the picker over Alice's folders.
  await pickFolder('.rule-editor .rule-folder', 'work');
  await waitUntil('the folder on its button', async () => (await text('.rule-editor .rule-folder')) === 'Work');
  await saveOn();
  await clickOn('.rule-save');
  await waitUntil('the editor to close', async () => !(await exists('.rule-editor')));
  await namesAre(['Invoices', 'Security alerts', 'Keep attachments', 'Newsletters']);
  const summary = await text(`${rule('Newsletters')} .row-detail`);
  if (summary !== 'From contains newsletter@example.com → Projects/Work') throw new Error(`summary: ${summary}`);

  // 2. Move it up, then edit it: it keeps its new place.
  await clickOn(`${rule('Newsletters')} .row-text`);
  await clickOn(tool('Move Up'));
  await namesAre(['Invoices', 'Security alerts', 'Newsletters', 'Keep attachments']);
  await clickOn(tool('Edit Rule'));
  await waitUntil('the editor on the rule', async () => (await editorTitle()) === 'Edit Rule');
  const conditions = await app.run(
    `return [...document.querySelectorAll('.rule-editor .rule-value')].map((input) => input.value)`,
  );
  if (JSON.stringify(conditions) !== JSON.stringify(['newsletter@example.com', 'Weekly'])) {
    throw new Error(`conditions: ${JSON.stringify(conditions)}`);
  }
  await app.type(await element('.rule-editor .entry-row input'), ' weekly');
  await saveOn();
  await clickOn('.rule-save');
  await namesAre(['Invoices', 'Security alerts', 'Newsletters weekly', 'Keep attachments']);
  await clickOn('.rules-dialog .dialog-header .pill');
  await waitUntil('the rules dialog to close', async () => !(await exists('.rules-dialog')));

  // 3. Create Rule… on the sale: From is its sender, Move to Projects/Home,
  // also apply to this folder: the sale moves out of the Inbox.
  await app.run(`[...document.querySelectorAll('.subject-line')]
    .find((s) => s.textContent === ${JSON.stringify(SALE)}).scrollIntoView({ block: 'center' })`);
  const sale = await app.find('xpath', `//*[contains(@class,"subject-line")][.="${SALE}"]`);
  await app.click(sale);
  await waitUntil('the sale selected', () =>
    app.run(`return [...document.querySelectorAll('[aria-selected="true"] .subject-line')]
      .some((s) => s.textContent === ${JSON.stringify(SALE)})`),
  );
  await openMainMenuItem(['Message', 'Create Rule…']);
  await waitUntil('the editor alone', async () => (await editorTitle()) === 'New Rule' && !(await exists('.rules-dialog')));
  const made = await app.run(`return {
    name: document.querySelector('.rule-editor .entry-row input').value,
    field: document.querySelector('.rule-editor .rule-field').value,
    op: document.querySelector('.rule-editor .rule-op').value,
    value: document.querySelector('.rule-editor .rule-value').value,
  }`);
  const wanted = { name: 'Mail from Northwind Deals', field: 'from', op: 'is', value: 'deals@newsletter.invalid' };
  if (Object.keys(wanted).some((key) => made[key] !== wanted[key])) throw new Error(`from the message: ${JSON.stringify(made)}`);
  await saveOffBecause('Choose a folder.');
  await pickFolder('.rule-editor .rule-folder', 'home');
  await saveOn();
  const alsoApply = '.rule-editor .switch[aria-label="Also apply to messages in this folder"]';
  await clickOn(alsoApply);
  await waitUntil('also apply on', () =>
    app.run(`return document.querySelector('${alsoApply}')?.getAttribute('aria-checked') === 'true'`),
  );
  await clickOn('.rule-save');
  await waitUntil('the editor to close', async () => !(await exists('.rule-editor')));
  await waitUntil('the sale to leave the inbox', async () => !(await listed(SALE)));
  // The rule is kept, last.
  await openMainMenuItem(['Rules']);
  await namesAre(['Invoices', 'Security alerts', 'Newsletters weekly', 'Keep attachments', 'Mail from Northwind Deals']);
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
