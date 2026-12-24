// Dragging mail over closed rows of the folder pane in the real app, with the
// headless shell's own pointer (so WebKitGTK's real drag events): a closed
// account and its closed "Folders" group open under the message, and it can
// be dropped on a folder that was out of sight when the drag began.
// Run with ALCEDO_MOCK=1 e2e/headless.sh e2e/run-e2e.sh drag-open.mjs.
import { takePointer } from './pointer.mjs';
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const ACCOUNT = '.account[aria-label="Alice Gmail"]';
const HEADING = `${ACCOUNT} .account-header`;
const GROUP = `${ACCOUNT} .personal-group .folder-button`;
const ROW = '.row[aria-rowindex="1"]:not(.placeholder)';

const app = await openApp(application);
try {
  const shown = (selector) => app.run(`return Boolean(document.querySelector('${selector}'))`);
  const isOpen = (selector) =>
    app.run(`return document.querySelector('${selector}')?.getAttribute('aria-expanded') === 'true'`);
  const middleOf = (selector) =>
    app.run(`
      const r = document.querySelector('${selector}').getBoundingClientRect();
      return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };`);
  const close = async (selector) => {
    if (await isOpen(selector)) await app.click(await app.find('css selector', selector));
    await waitUntil(`${selector} to close`, async () => !(await isOpen(selector)));
  };

  await waitUntil('the first row', () => shown(ROW), 30_000);
  await app.click(await app.find('css selector', `${ACCOUNT} .folder-button.kind-inbox`));
  await waitUntil('the inbox', () => shown(`${ACCOUNT} .kind-inbox[aria-current="true"]`));
  await waitUntil('its first row', () => shown(ROW));
  await close(GROUP);
  await close(HEADING);

  const pointer = await takePointer(app);
  const from = await middleOf(`${ROW} .subject-line`);
  await pointer.moveTo(from);
  await pointer.hold('left');
  // The drag's first move reaches the page without a position.
  await pointer.moveTo({ x: from.x - 30, y: from.y + 10 });
  await pointer.moveTo({ x: from.x - 60, y: from.y + 10 });
  await pointer.moveTo(await middleOf(HEADING));
  await waitUntil('the account to open under the message', () => isOpen(HEADING));
  await pointer.moveTo(await middleOf(GROUP));
  await waitUntil('the "Folders" group to open under the message', () => isOpen(GROUP));

  // A few moves, as a hand makes: WebKitGTK sends the dragover that takes the
  // message only after the move that enters the folder, and its answer reaches
  // the shell with the move after that.
  const inside = await middleOf(`${ACCOUNT} .personal-group + .folder .folder-name`);
  await pointer.moveTo(inside);
  for (const step of [3, 6, 9]) await pointer.moveTo({ x: inside.x + step, y: inside.y });
  await pointer.release('left');
  await waitUntil('the message to move', () =>
    app.run(`return [...document.querySelectorAll('.toast-text')].some((t) => t.textContent.startsWith('Message moved'))`),
  );
  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
