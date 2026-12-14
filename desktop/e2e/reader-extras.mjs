// Phase 7.6 in the real app on the extras demo (ALCEDO_MOCK=extras):
//  - a reaction mail shows the mail it reacts to inside its frame, with no
//    <script> element, no script run and no remote picture loaded;
//  - Unsubscribe asks first; Cancel does nothing; one-click then reaches only
//    the mock engine (its toast says so; the system opener stub stays empty);
//  - the verification-code box shows the code and Copy puts it on the
//    recording clipboard (a log file), never the real one;
//  - a reaction is sent to the mock engine (its toast; nothing else is reached).
// Run: ALCEDO_MOCK=extras e2e/headless.sh e2e/run-e2e.sh reader-extras.mjs
import { readFileSync } from 'node:fs';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, counterLog] = process.argv.slice(2);
const opened = () => readFileSync(process.env.E2E_OPENED_LOG, 'utf8').split('\n').filter(Boolean);
const copied = () =>
  readFileSync(process.env.ALCEDO_E2E_CLIPBOARD_LOG, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((line) => JSON.parse(line));
const requests = () => readFileSync(counterLog, 'utf8').split('\n').filter(Boolean);

const app = await openApp(application);
const failures = [];
const text = (selector) => app.run(`return document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`);
const subject = () => text('.reader-subject');
const dialogText = () => text('[role=alertdialog]');
const toast = () => text('.toast-text');

async function openMail(title) {
  // The list scrolls inside a small window: bring the row into view first.
  const row = await waitUntil(`the row "${title}"`, () =>
    app.find('xpath', `//*[contains(@class, 'row')][.//*[normalize-space()='${title}']]`).catch(() => null),
  );
  await app.run(`document.querySelectorAll('.row').forEach((r) => {
    if (r.textContent.includes(${JSON.stringify(title)})) r.scrollIntoView({ block: 'center' });
  })`);
  await app.click(row);
  await waitUntil(`the mail "${title}"`, async () => (await subject()) === title);
  await pause(600);
}
const clickButton = async (label) =>
  app.click(await app.find('xpath', `//button[normalize-space()='${label}' or @aria-label='${label}']`));
const answer = async (label) => {
  await app.click(await app.find('xpath', `//*[@role='alertdialog']//button[normalize-space()='${label}']`));
  await waitUntil('the question to close', async () => !(await dialogText()));
};
const hasButton = (label) =>
  app.run(`return [...document.querySelectorAll('button')].some((b) => b.textContent.trim() === ${JSON.stringify(label)})`);

try {
  // 1. The reaction mail is the newest and open at start.
  await waitUntil('the reaction mail', async () => (await subject()).startsWith('Priya reacted'), 30_000);
  await waitUntil('its frame', () => app.run("return Boolean(document.querySelector('iframe.mail-frame'))"));
  await pause(1500);
  await app.frame(await app.find('css selector', 'iframe.mail-frame'));
  const inside = await app.run(`return {
    text: document.body.textContent,
    scripts: document.querySelectorAll('script').length,
    ran: typeof window.__reactionScriptRan !== 'undefined',
  }`);
  await app.topFrame();
  console.log(JSON.stringify({ reactionFrame: { ...inside, text: inside.text.slice(0, 160) } }));
  if (!inside.text.includes('Thanks for the review')) failures.push("the reaction mail's original is not in its frame");
  if (inside.scripts !== 0) failures.push(`${inside.scripts} script elements in the reaction frame`);
  if (await app.alertOpen()) failures.push('a script ran in the reaction frame (a dialog opened)');
  if (requests().length !== 0) failures.push(`the reaction mail reached the network: ${requests().join(', ')}`);
  // The reaction mail cannot itself be reacted to; the button says why.
  const why = await app.run(`return document.querySelector('.reaction-add')?.title ?? null`);
  const off = await app.run(`return document.querySelector('.reaction-add')?.getAttribute('aria-disabled') === 'true'`);
  if (off !== true || !why) failures.push(`a reaction offers a reaction: disabled=${off} title=${why}`);

  // 2. One-click unsubscribe: Cancel first, then accept.
  await openMail('Weekly deals');
  await waitUntil('the Unsubscribe button', () => hasButton('Unsubscribe'));
  await clickButton('Unsubscribe');
  const asked = await waitUntil('the Unsubscribe question', dialogText);
  console.log(JSON.stringify({ asked }));
  if (!/^Unsubscribe from /.test(asked)) failures.push(`the question was: ${asked}`);
  await answer('Cancel');
  await pause(500);
  if ((await toast()).startsWith('Unsubscribed')) failures.push('Cancel still unsubscribed');
  await clickButton('Unsubscribe');
  await waitUntil('the question again', dialogText);
  await app.click(await app.find('xpath', "//*[@role='alertdialog']//button[normalize-space()='Unsubscribe']"));
  const done = await waitUntil('the unsubscribed toast', async () => ((await toast()).startsWith('Unsubscribed from') ? toast() : ''));
  console.log(JSON.stringify({ done }));
  await waitUntil('the label to change', () => hasButton('Unsubscribed'));
  const stillOn = await app.run(
    "return [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Unsubscribed')?.disabled",
  );
  if (stillOn !== true) failures.push('the Unsubscribed button can be pressed again');
  await pause(1000);
  if (opened().length !== 0) failures.push(`one-click opened something outside: ${opened().join(', ')}`);
  if (requests().length !== 0) failures.push(`one-click reached the network: ${requests().join(', ')}`);

  // 3. The verification code.
  await openMail('Your verification code');
  const code = await waitUntil('the code box', async () => (await text('.otp-code')) || '');
  if (code.replace(/\s/g, '') !== '482913') failures.push(`the code shows ${JSON.stringify(code)}`);
  await clickButton('Copy');
  await waitUntil('the clipboard', () => (copied().length > 0 ? copied() : null)).catch(() => []);
  console.log(JSON.stringify({ copied: copied() }));
  if (copied().at(-1) !== '482913') failures.push(`the clipboard log holds ${JSON.stringify(copied())}`);
  const copyToast = await waitUntil('the Code copied toast', async () => ((await toast()).startsWith('Code copied') ? toast() : '')).catch(
    () => '',
  );
  if (!copyToast) failures.push(`no "Code copied" toast, saw "${await toast()}"`);
  // The recording clipboard is the only one: nothing was sent over the network.
  if (requests().length !== 0) failures.push('copying reached the network');

  // 4. A reaction: the quick picker, the mock engine's toast, the new chip.
  await openMail('Quarterly numbers (signed)');
  await waitUntil('the reaction button', () => app.run("return Boolean(document.querySelector('.reaction-add:not([aria-disabled])'))"));
  await app.click(await app.find('css selector', '.reaction-add'));
  await app.click(await app.find('xpath', "//button[@aria-label='Celebrate']"));
  const sent = await waitUntil('the reaction toast', async () => ((await toast()).startsWith('Sent reaction') ? toast() : '')).catch(() => '');
  console.log(JSON.stringify({ sent }));
  if (!sent.includes('🎉')) failures.push(`the reaction toast was "${sent}"`);
  // The demo's list does not change with a send (GNOME's demo is the same), so
  // the "You" chip is gone once it is sent; Rust's state tests cover the chip.
  await pause(300);
  await app.run("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
  if (requests().length !== 0) failures.push('the reaction reached the network');
  if (opened().length !== 0) failures.push(`the reaction opened something outside: ${opened().join(', ')}`);

  if ((await app.windows()).length !== 1) failures.push('another window opened');
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: reaction original sanitised; unsubscribe asks and is mock-only; code copied to the recording clipboard; reaction sent to the mock');
