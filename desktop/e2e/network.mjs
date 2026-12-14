// The network state and the sync-error toast in the real app, on mock data
// whose server drops the connection on every sync, with the system's network
// fixed at Offline. Run with
// ALCEDO_MOCK=network-error ALCEDO_E2E_NETWORK=offline ... run-e2e.sh network.mjs.
//
// The status bar says Offline from the start (the override sends no change,
// so this is the state read at start). A dropped connection during a sync
// the person did not ask for by a save is logged without a toast, as GNOME
// does while offline. Right after a command of the person's own (here a new
// folder on the same account), the next error is its answer and toasts
// (Phase 5 review finding 9); the one after that is background again.

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const F5 = '';
const ENTER = '';
const ESCAPE = '';
const ERROR_TEXT = 'Connection reset by peer';
const ACCOUNT = 'Alice Gmail';

const app = await openApp(application);
try {
  const count = (selector) => app.run(`return document.querySelectorAll('${selector}').length`);
  const text = (selector) => app.run(`return document.querySelector('${selector}')?.textContent ?? ''`);
  const clickOn = async (selector) => app.click(await app.find('css selector', selector));
  const gone = (selector, ms = 15_000) =>
    waitUntil(`${selector} to go away`, async () => (await count(selector)) === 0, ms);
  const syncNow = async () => app.type(await app.find('css selector', '.list-scroll'), F5);
  /** The failures the activity log holds now (the dialog is opened and closed again). */
  const failuresLogged = async () => {
    await clickOn('.status-activity');
    await waitUntil('the activity dialog', async () => (await count('.activity')) === 1);
    const failures = await app.run(
      `return [...document.querySelectorAll('.activity-row.failure .activity-row-title')]
        .filter((title) => title.textContent.includes('${ERROR_TEXT}')).length`,
    );
    await app.type(await app.find('css selector', 'body'), ESCAPE);
    await gone('.activity', 2_000);
    return failures;
  };
  const failuresReach = (wanted) =>
    waitUntil(`${wanted} logged failures`, async () => (await failuresLogged()) >= wanted);
  const noToast = async (why) => {
    // The toast would come with the same answer the log took; a moment more
    // for its patch.
    await new Promise((resolve) => setTimeout(resolve, 500));
    if ((await count('.toast')) !== 0) throw new Error(`${why}: a toast showed: ${await text('.toast-text')}`);
  };

  await waitUntil('the list', async () => (await count('.row:not(.placeholder)')) > 0, 30_000);

  // The state read at start, in the icon's name and tooltip.
  await waitUntil('the network icon', async () => (await count('.status-network')) === 1);
  const label = await app.run(`return document.querySelector('.status-network').getAttribute('aria-label')`);
  const title = await app.run(`return document.querySelector('.status-network').getAttribute('title')`);
  if (label !== 'Offline' || title !== 'Offline') throw new Error(`the network icon says ${label} / ${title}`);
  if ((await count('.status-network.status-network-offline')) !== 1) throw new Error('not drawn as offline');
  if ((await count('.status-bar > :last-child.status-network')) !== 1) throw new Error('not last in the bar');

  // Background: Sync now on the inbox. Logged, no toast.
  await clickOn(`.account[aria-label="${ACCOUNT}"] .folder-button.kind-inbox`);
  await waitUntil('the inbox to open', async () => (await count('.folder-button[aria-current="true"]')) > 0);
  await syncNow();
  await failuresReach(1);
  await noToast('a background error while offline');

  // A command of the person's own on the same account: a new folder from the
  // account heading's menu (the right-click event is made in the page, as in
  // folders.mjs, since WebKitWebDriver's right-click also clicks).
  await app.run(`
    const target = document.evaluate('//*[@aria-label="${ACCOUNT}"]//button[contains(@class,"account-header")]',
      document, null, 9, null).singleNodeValue;
    target.scrollIntoView({ block: 'center' });
    const { x, y } = target.getBoundingClientRect();
    target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x + 40, clientY: y + 10 }));
    return 1;`);
  await waitUntil('the menu item New Folder…', () =>
    app.run(`return [...document.querySelectorAll('.menu button')].some((b) => b.textContent === 'New Folder…')`),
  );
  await app.click(await app.find('xpath', '//button[@role="menuitem"][.="New Folder…"]'));
  await waitUntil('the folder dialog', async () => (await count('.folder-editor input')) === 1);
  await app.type(await app.find('css selector', '.folder-editor input'), `network check${ENTER}`);
  await waitUntil('the new folder to open', async () =>
    (await text(`.account[aria-label="${ACCOUNT}"] .folder-button[aria-current="true"] .folder-name`)) ===
    'network check',
  );

  // Its account's next error is the answer: it toasts, offline or not.
  await syncNow();
  await waitUntil('the error toast', async () => (await text('.toast-text')).includes(ERROR_TEXT));
  await clickOn('.toast-close');
  await gone('.toast', 2_000);
  await failuresReach(2);

  // The mark is used up: the next one is background again.
  await syncNow();
  await failuresReach(3);
  await noToast('the second error after the command');

  console.log('network.mjs passed');
} finally {
  await app.close();
}
