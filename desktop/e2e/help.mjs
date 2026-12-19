// The help window (task 5.8), in the real app on mock data.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh help.mjs.
//
// 1. F1 opens a second window on the help page at Overview, light, with the
//    Overview link marked.
// 2. The page reaches nothing: a fetch, a picture, a new window and a move to
//    another page (the counter server's, an app page, a mail) are all refused
//    and the counter server hears nothing. Its own section links still work.
// 3. The page has no IPC: a command asked from it never answers and does
//    nothing (About does not open in the main window), where the same command
//    from the main window opens About.
// 4. Each "?" the desktop has opens the same window at its section:
//    Preferences (every group's, Accounts, an account's From addresses),
//    Contacts, Rules, the search row and its filters, the composer, and the
//    main menu's Help.
// 5. Dark in Preferences loads the open help page again dark, at the section
//    it showed.
//
// Closing a window as a person does (its close button) is not done here:
// WebDriver's own window close leaves Tauri's window behind, and this shell
// gives no way to press a window's close button. F1 after a real close, and
// help going with the main window, were checked once through the shell
// (5.8 report) and are on the owner's by-hand list.
//
// HELP_SHOT_DIR (optional): WebDriver captures of the help window at
// Overview and at Message rules go there, for the side-by-side pictures.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, counterLog] = process.argv.slice(2);
if (!process.env.ALCEDO_DESKTOP_CONFIG_DIR) throw new Error('run through run-e2e.sh: ALCEDO_DESKTOP_CONFIG_DIR is not set');
const SHOTS = process.env.HELP_SHOT_DIR;

const F1 = '\uE031';
const HELP_PAGE = 'alcedo-mail://localhost/help/';
const COUNTER = 'http://127.0.0.1:18080';
const PREFS = '.prefs-dialog';
const menuItem = (label) => `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="${label}"]]`;
const counterLines = () =>
  readFileSync(counterLog, 'utf8')
    .split('\n')
    .filter((line) => line.trim());

const app = await openApp(application);
const failures = [];
const check = (what, ok, detail) => {
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const byXpath = (what, xpath) => waitUntil(what, () => app.find('xpath', xpath).catch(() => null));
  const clickOn = (selector) =>
    waitUntil(`${selector} to take a click`, async () => {
      try {
        await app.click(await element(selector));
        return true;
      } catch (error) {
        if (!/no such element|not interactable|stale element/.test(error.message)) throw error;
        return false;
      }
    });
  const press = (key) =>
    app.request('POST', '/actions', {
      actions: [{ type: 'key', id: 'keyboard', actions: [{ type: 'keyDown', value: key }, { type: 'keyUp', value: key }] }],
    });
  const toWindow = (handle) => app.request('POST', '/window', { handle });

  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);
  const main = await app.request('GET', '/window');

  /** What the help window shows, read from inside it; the main window is
   * current again afterwards. */
  let help = null;
  const helpState = async () => {
    await toWindow(help);
    try {
      return {
        url: await app.url(),
        dark: await value(`document.documentElement.classList.contains('dark')`),
        marked: await value(`[...document.querySelectorAll('nav a.active')].map((a) => a.getAttribute('href')).join(',')`),
        title: await value('document.title'),
      };
    } finally {
      await toWindow(main);
    }
  };
  const inHelp = async (script) => {
    await toWindow(help);
    try {
      return await app.run(script);
    } finally {
      await toWindow(main);
    }
  };
  const waitForHelp = (what, theme, topic) =>
    waitUntil(
      `help at ${topic} (${what})`,
      async () => {
        const state = await helpState();
        return state.url === `${HELP_PAGE}?theme=${theme}#${topic}` && state.marked === `#${topic}` && state.dark === (theme === 'dark')
          ? state
          : null;
      },
      15_000,
    );
  /** Press the "?" `selector` (or run `open`) and see help move to `topic`.
   * The page is first moved to another section, so the move is seen. */
  const opensHelpAt = async (what, topic, open) => {
    const elsewhere = topic === 'overview' ? 'shortcuts' : 'overview';
    await inHelp(`location.hash = '#${elsewhere}'`);
    await waitUntil(`help to leave for ${elsewhere}`, async () => (await helpState()).marked === `#${elsewhere}`);
    await open();
    await waitForHelp(what, 'light', topic);
    const windows = (await app.windows()).length;
    check(`${what}: one help window`, windows === 2, windows);
  };
  const shot = async (name) => {
    if (!SHOTS) return;
    await toWindow(help);
    await pause(400);
    writeFileSync(join(SHOTS, `${name}.png`), Buffer.from(await app.screenshot(), 'base64'));
    await toWindow(main);
  };

  // 1. F1: a second window on the help page, at Overview, light.
  await press(F1);
  help = await waitUntil('a help window', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  const first = await waitForHelp('F1', 'light', 'overview');
  check('the page title', first.title === 'Alcedo Help', first.title);
  console.log('F1 opened help at overview');
  await shot('help-overview');

  // 2. The page reaches nothing; its own links work.
  const reached = await inHelp(`
    const tries = [];
    const fetched = fetch('${COUNTER}/fetch').then(() => 'fetched', () => 'refused');
    const picture = new Image();
    const pictured = new Promise((done) => {
      picture.onload = () => done('loaded');
      picture.onerror = () => done('refused');
      setTimeout(() => done('no answer'), 3000);
    });
    picture.src = '${COUNTER}/picture';
    document.body.appendChild(picture);
    let opened;
    try {
      opened = window.open('${COUNTER}/window') ? 'opened' : 'refused';
    } catch (error) {
      opened = 'refused';
    }
    return Promise.all([fetched, pictured]).then(([fetchedAs, picturedAs]) => {
      picture.remove();
      return { fetchedAs, picturedAs, opened };
    });
  `);
  check('a fetch from help', reached.fetchedAs === 'refused', reached);
  check('a picture in help', reached.picturedAs !== 'loaded', reached);
  check('a window from help', (await app.windows()).length === 2, await app.windows());
  for (const target of [`${COUNTER}/move`, 'tauri://localhost/index.html', 'alcedo-mail://localhost/msg/1', `${HELP_PAGE}?theme=blue#overview`, `${HELP_PAGE}x?theme=light#overview`]) {
    await inHelp(`location.href = ${JSON.stringify(target)}`);
    await pause(700);
    const state = await helpState();
    check(`help moved to ${target}`, state.url.startsWith(`${HELP_PAGE}?theme=light#`), state.url);
  }
  // Its own section links.
  await toWindow(help);
  await app.click(await app.find('css selector', 'nav a[href="#privacy"]'));
  await toWindow(main);
  await waitUntil('the Privacy link to work', async () => (await helpState()).marked === '#privacy');

  // 3. No IPC from help; the same command from the main window works.
  const asked = (command, args) => `
    const internals = window.__TAURI_INTERNALS__;
    if (!internals || typeof internals.invoke !== 'function') return 'no ipc object';
    return Promise.race([
      internals.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).then((answer) => 'answered: ' + JSON.stringify(answer), (error) => 'refused: ' + String(error)),
      new Promise((done) => setTimeout(() => done('no answer'), 3000)),
    ]);
  `;
  const aboutOpen = () => value(`document.querySelector('.about-dialog') !== null`);
  for (const [command, args] of [
    ['intent', { intent: { type: 'OpenAbout' } }],
    ['plugin:event|listen', { event: 'patch', target: { kind: 'Any' }, handler: 0 }],
    ['app_ready', {}],
  ]) {
    const answer = await inHelp(asked(command, args));
    console.log(`help asked ${command}: ${answer}`);
    check(`${command} from help`, !answer.startsWith('answered'), answer);
  }
  await pause(1000);
  check('About after the help window asked for it', !(await aboutOpen()), 'open');
  const control = await app.run(asked('intent', { intent: { type: 'OpenAbout' } }));
  check('the same command from the main window', control.startsWith('answered'), control);
  await waitUntil('About from the main window', aboutOpen);
  await clickOn('.about-close .round-close');
  await waitUntil('About to close', async () => !(await aboutOpen()));

  // 4. Every "?".
  const openPreferences = async () => {
    await clickOn('button[aria-label="Main Menu"]');
    await app.click(await byXpath('Preferences in the main menu', menuItem('Preferences')));
    await waitUntil('the Preferences window', () => value(`Boolean(document.querySelector('${PREFS}'))`));
  };
  const seen = new Set();
  await openPreferences();
  const tabs = await value(`[...document.querySelectorAll('${PREFS} .prefs-tab')].map((tab) => tab.textContent)`);
  for (const label of tabs) {
    await clickOn(`${PREFS} .prefs-tab:nth-child(${tabs.indexOf(label) + 1})`);
    await waitUntil(`the ${label} tab`, async () =>
      (await value(`document.querySelector('${PREFS} .prefs-tab[aria-selected="true"]')?.textContent`)) === label,
    );
    await pause(200);
    const topics = await value(`[...document.querySelectorAll('${PREFS} button[data-help-topic]')].map((b) => b.dataset.helpTopic)`);
    for (const [index, topic] of topics.entries()) {
      await opensHelpAt(`${label} "?" ${index + 1}`, topic, async () => {
        // The driver does not scroll to a button that lies just under the tab bar.
        await app.run(`document.querySelectorAll('${PREFS} button[data-help-topic]')[${index}].scrollIntoView({ block: 'center' })`);
        const buttons = await app.request('POST', '/elements', { using: 'css selector', value: `${PREFS} button[data-help-topic]` });
        await app.click(Object.values(buttons[index])[0]);
      });
      seen.add(topic);
    }
    console.log(`${label}: ${topics.join(', ') || 'no "?"'}`);
  }
  // An account's page: From addresses.
  await clickOn(`${PREFS} .prefs-tab:nth-child(${tabs.indexOf('Accounts') + 1})`);
  await app.click(await byXpath('Alice Gmail', `//*[contains(@class,"prefs-dialog")]//button[.//*[contains(@class,"row-title")][.="Alice Gmail"]]`));
  await waitUntil('the account page', () => value(`Boolean(document.querySelector('${PREFS} button[data-help-topic="identities"]'))`));
  await opensHelpAt('From addresses', 'identities', () => clickOn(`${PREFS} button[data-help-topic="identities"]`));
  seen.add('identities');
  await clickOn(`${PREFS} .round-close`);
  await waitUntil('Preferences to close', async () => !(await value(`Boolean(document.querySelector('${PREFS}'))`)));

  // Contacts.
  await clickOn('.rail button[aria-label="Contacts"]');
  await opensHelpAt('Contacts', 'contacts', () => clickOn('.contacts-pane button[data-help-topic="contacts"]'));
  seen.add('contacts');
  await clickOn('.rail button[aria-label="Mail"]');

  // Rules.
  await clickOn('button[aria-label="Main Menu"]');
  await app.click(await byXpath('Rules in the main menu', menuItem('Rules')));
  await waitUntil('the rules dialog', () => value(`Boolean(document.querySelector('.rules-dialog'))`));
  await opensHelpAt('Rules', 'rules', () => clickOn('.rules-dialog button[data-help-topic="rules"]'));
  await shot('help-rules');
  seen.add('rules');
  await clickOn('.rules-dialog .dialog-header .pill');
  await waitUntil('the rules dialog to close', async () => !(await value(`Boolean(document.querySelector('.rules-dialog'))`)));

  // Search: next to the field, and on the filters while searching.
  await opensHelpAt('the search row', 'search', () => clickOn('.search-row button[data-help-topic="search"]'));
  await app.type(await element('.search-field input'), 'from:alice\uE007');
  await waitUntil('the filters', () => value(`Boolean(document.querySelector('.search-filters button[data-help-topic="search"]'))`), 15_000);
  await opensHelpAt('the search filters', 'search', () => clickOn('.search-filters button[data-help-topic="search"]'));
  seen.add('search');
  await clickOn('.search-clear');

  // The composer.
  await clickOn('.rail-button[aria-label="Compose"]');
  await waitUntil('the composer', () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));
  await opensHelpAt('the composer', 'compose', () => clickOn('.composer button[data-help-topic="compose"]'));
  seen.add('compose');
  await clickOn('.composer [aria-label="Discard Draft"]');
  await pause(500);
  if (await value(`Boolean(document.querySelector('.dialog-buttons .destructive'))`)) await clickOn('.dialog-buttons .destructive');
  await waitUntil('the composer to go', async () => !(await value(`Boolean(document.querySelector('.composer:not([hidden])'))`)));

  // The main menu's Help.
  await opensHelpAt('the main menu', 'overview', async () => {
    await clickOn('button[aria-label="Main Menu"]');
    await app.click(await byXpath('Help in the main menu', menuItem('Help')));
  });
  seen.add('overview');

  const wanted = ['overview', 'accounts', 'identities', 'search', 'reading', 'compose', 'snippets', 'rules', 'contacts', 'privacy', 'notifications', 'appearance', 'keyboard'];
  const missing = wanted.filter((topic) => !seen.has(topic));
  check('sections no "?" opened', missing.length === 0, missing);
  console.log(`"?" opened: ${[...seen].sort().join(', ')}`);

  // 5. Dark reloads the open page dark, at the section it shows.
  await inHelp(`location.hash = '#keyboard'`);
  await waitUntil('help at Keyboard', async () => (await helpState()).marked === '#keyboard');
  await openPreferences();
  await clickOn(`${PREFS} .prefs-tab:nth-child(${tabs.indexOf('Appearance') + 1})`);
  await app.click(await byXpath('Dark', `//*[contains(@class,"prefs-toggles")]//button[.="Dark"]`));
  await waitForHelp('Dark', 'dark', 'keyboard');
  console.log('Dark reloaded help dark at keyboard');
  await shot('help-keyboard-dark');

  const heard = counterLines();
  check('the counter server heard nothing', heard.length === 0, heard);
  console.log(`counter server lines: ${heard.length}`);
} catch (error) {
  failures.push(error.message);
} finally {
  await app.close();
}
if (failures.length) {
  console.error('FAILED:\n' + failures.join('\n'));
  process.exit(1);
}
console.log('help: ok');
