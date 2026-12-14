// Phase 7.5 (with 7.3): the account page's OpenPGP group in the real app, on
// the standard demo (ALCEDO_MOCK=1 e2e/headless.sh e2e/run-e2e.sh pgp-account.mjs).
// The mock engine answers every key command and records it; nothing real is
// made, read or sent.
//
//  1. Alice has no key: the rows say so; Generate and Import show, Export,
//     Remove and Sign outgoing are off.
//  2. Generate: an empty passphrase, then two that differ, keep the dialog
//     open with Rust's reason; matching ones close it and the key row shows
//     the fingerprint; Generate and Import are gone.
//  3. Export puts a public key block on the recording clipboard and the toast
//     says "Public key copied (...)".
//  4. Sign outgoing goes on and off.
//  5. Remove asks first: Cancel keeps the key, Remove takes it.
//  6. Import: a file from the pick folder (a made-up key text), then its
//     passphrase dialog (one field); the key row shows a fingerprint again.
//
// The typed passphrases, and the key text of the file, are checked to be in no
// page storage, no clipboard line, no line of the app's own log (written at
// trace level through a wrapper), the driver's log, or anything this check
// printed. WebKitWebDriver types capitals as small letters, so what is typed
// here is in small letters.
import { chmodSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const pickDir = process.env.ALCEDO_E2E_PICK_DIR;
const clipboardLog = process.env.ALCEDO_E2E_CLIPBOARD_LOG;
if (!pickDir || !clipboardLog) throw new Error('run it through run-e2e.sh');
const work = dirname(clipboardLog);

const PASSPHRASE = 'pgp-pass-7.5-e2e-only-1c4d';
const WRONG = 'pgp-wrong-7.5-e2e-only-8e0a';
const IMPORT_PASSPHRASE = 'pgp-import-7.5-e2e-only-5b7e';
const KEY_TEXT = 'e2e-test-only-secret-key-7.5-0badc0de';
const SECRETS = [PASSPHRASE, WRONG, IMPORT_PASSPHRASE, KEY_TEXT];
const FINGERPRINT = 'a1ce 00a1 ce00 a1ce 00a1 ce00 a1ce 00a1 ce00 a1ce';

// The app writes its own log (every level) to a file through a wrapper, since
// WebKitWebDriver swallows its output.
const appLog = join(work, 'pgp-app.log');
const wrapper = join(work, 'pgp-app');
writeFileSync(appLog, '');
writeFileSync(wrapper, `#!/bin/sh\nRUST_LOG=trace exec "${application}" "$@" >>"${appLog}" 2>&1\n`);
chmodSync(wrapper, 0o755);
writeFileSync(join(pickDir, 'e2e-test-only-key.asc'), `-----BEGIN PGP PRIVATE KEY BLOCK-----\n\n${KEY_TEXT}\n-----END PGP PRIVATE KEY BLOCK-----\n`);

const printed = [];
const say = (line) => {
  printed.push(line);
  console.log(line);
};

const PREFS = '.prefs-dialog';
const app = await openApp(wrapper);
const failures = [];
try {
  const value = (expression) => app.run(`return ${expression}`);
  const element = (selector) => app.find('css selector', selector);
  const clipboard = () => readFileSync(clipboardLog, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line));
  const group = `//*[contains(@class,"prefs-dialog")]//section[.//h3[.="OpenPGP"]]`;
  const rowTitle = (title) => `${group}//*[contains(@class,"row-title")][.="${title}"]`;
  const rowDetail = async (title) =>
    value(`document.evaluate('${rowTitle(title)}', document, null, 9, null).singleNodeValue?.parentElement.querySelector('.row-detail')?.textContent ?? null`);
  const hasRow = (title) =>
    value(`Boolean(document.evaluate('${rowTitle(title)}', document, null, 9, null).singleNodeValue)`);
  const rowButton = (title) =>
    `${group}//button[.//*[contains(@class,"row-title")][.="${title}"] or normalize-space()="${title}"]`;
  const buttonState = (title) =>
    value(`document.evaluate('${rowButton(title)}', document, null, 9, null).singleNodeValue?.disabled ?? null`);
  const press = async (title) => {
    const button = await waitUntil(`the ${title} row`, () => app.find('xpath', rowButton(title)).catch(() => null));
    await app.run(`document.evaluate('${rowButton(title)}', document, null, 9, null).singleNodeValue.scrollIntoView({ block: 'center' })`);
    await app.click(button);
  };
  const dialogText = () => value(`document.querySelector('[role=alertdialog]')?.innerText ?? ''`);
  const dialogButton = async (label) =>
    app.click(await waitUntil(`${label} in the dialog`, () => app.find('xpath', `//*[@role='alertdialog']//button[normalize-space()='${label}']`).catch(() => null)));
  const dialogGone = () => waitUntil('the dialog to close', async () => !(await dialogText()));
  const typeInto = async (placeholder, text) =>
    app.type(await waitUntil(`the ${placeholder} field`, () => element(`[role=alertdialog] input[placeholder="${placeholder}"]`).catch(() => null)), text);
  const error = () => value(`document.querySelector('[role=alertdialog] .passphrase-error')?.textContent ?? ''`);
  const toasts = () =>
    value(`[...document.querySelectorAll('.toast-text, .dialog-toast')].map((t) => t.textContent).join('|')`);
  const signOn = () => value(`document.evaluate('${group}//*[@role="switch"]', document, null, 9, null).singleNodeValue?.getAttribute('aria-checked') === 'true'`);

  // Preferences -> Accounts -> Alice.
  await waitUntil('the folders', async () => (await value(`document.querySelectorAll('.account').length`)) === 3, 30_000);
  await app.click(await element('button[aria-label="Main Menu"]'));
  await app.click(
    await waitUntil('Preferences in the main menu', () =>
      app.find('xpath', `//button[@role="menuitem"][.//*[contains(@class,"menu-label")][.="Preferences"]]`).catch(() => null),
    ),
  );
  await app.click(
    await waitUntil('the Accounts tab', () =>
      app.find('xpath', `//*[contains(@class,"prefs-tabs")]//button[.//span[.="Accounts"]]`).catch(() => null),
    ),
  );
  await app.click(
    await waitUntil("Alice's row", () =>
      app.find('xpath', `//*[contains(@class,"prefs-dialog")]//button[.//*[.="Alice Gmail"]]`).catch(() => null),
    ),
  );
  await waitUntil('the OpenPGP group', () => hasRow('OpenPGP key'));

  // 1. No key.
  const noKey = await rowDetail('OpenPGP key');
  say(JSON.stringify({ noKey }));
  if (noKey !== 'No key configured for this account') failures.push(`the key row said ${noKey}`);
  if (!(await hasRow('Generate key')) || !(await hasRow('Import key'))) failures.push('Generate or Import is missing without a key');
  if ((await buttonState('Export public key')) !== true) failures.push('Export is on without a key');
  if ((await buttonState('Remove OpenPGP key')) !== true) failures.push('Remove is on without a key');
  if ((await buttonState('Sign outgoing mail')) !== null && (await signOn())) failures.push('Sign outgoing is on without a key');

  // 2. Generate: an empty passphrase, a different one, then a good one.
  await press('Generate key');
  const asked = await waitUntil('the passphrase dialog', dialogText);
  if (!asked.startsWith('Choose a passphrase')) failures.push(`the dialog said ${asked.split('\n')[0]}`);
  await dialogButton('Continue');
  await waitUntil('the empty refusal', async () => (await error()) !== '');
  if ((await error()) !== 'Enter a passphrase.') failures.push(`an empty passphrase gave "${await error()}"`);
  await typeInto('Passphrase', PASSPHRASE);
  await typeInto('Confirm passphrase', WRONG);
  await dialogButton('Continue');
  await waitUntil('the mismatch refusal', async () => (await error()) === 'The passphrases do not match.');
  if (!(await dialogText())) failures.push('a mismatch closed the dialog');
  // Fix the confirmation: select all, retype.
  const confirmBox = await element('[role=alertdialog] input[placeholder="Confirm passphrase"]');
  await app.type(confirmBox, 'a'); // Ctrl+A, Backspace
  await app.type(confirmBox, PASSPHRASE);
  await dialogButton('Continue');
  await dialogGone();
  await waitUntil('the fingerprint', async () => (await rowDetail('OpenPGP key')) === `Fingerprint ${FINGERPRINT}`);
  say(JSON.stringify({ generated: await rowDetail('OpenPGP key') }));
  if ((await hasRow('Generate key')) || (await hasRow('Import key'))) failures.push('Generate or Import still show with a key');
  if (await value(`document.body.innerHTML.includes(${JSON.stringify(PASSPHRASE)})`)) failures.push('the passphrase is in the page');

  // 3. Export: the recording clipboard and the toast.
  await press('Export public key');
  const copied = await waitUntil('the public key on the clipboard', () => (clipboard().length > 0 ? clipboard() : null));
  if (!copied.at(-1).startsWith('-----BEGIN PGP PUBLIC KEY BLOCK-----')) failures.push('the clipboard does not hold a public key block');
  const toast = await waitUntil('the export toast', async () => ((await toasts()).includes('Public key copied') ? toasts() : ''));
  say(JSON.stringify({ toast }));
  if (!toast.includes(`Public key copied (${FINGERPRINT})`)) failures.push(`the export toast said ${toast}`);

  // 4. Sign outgoing on, then off.
  const sign = `${group}//*[@role="switch"]`;
  await app.click(await app.find('xpath', sign));
  await waitUntil('Sign outgoing on', signOn);
  await app.click(await app.find('xpath', sign));
  await waitUntil('Sign outgoing off', async () => !(await signOn()));

  // 5. Remove: Cancel keeps the key, Remove takes it.
  await press('Remove OpenPGP key');
  const question = await waitUntil('the remove question', dialogText);
  if (!question.startsWith('Remove OpenPGP key?')) failures.push(`the question said ${question.split('\n')[0]}`);
  await dialogButton('Cancel');
  await dialogGone();
  if (!(await rowDetail('OpenPGP key')).startsWith('Fingerprint')) failures.push('Cancel removed the key');
  await press('Remove OpenPGP key');
  await waitUntil('the question again', dialogText);
  await dialogButton('Remove');
  await dialogGone();
  await waitUntil('the key to go', async () => (await rowDetail('OpenPGP key')) === 'No key configured for this account');

  // 6. Import from the pick folder, with its own passphrase.
  await press('Import key');
  await waitUntil('the import dialog', async () => (await dialogText()).startsWith('Import OpenPGP key'));
  if (await element('[role=alertdialog] input[placeholder="Confirm passphrase"]').catch(() => null)) failures.push('the import dialog has a confirmation field');
  await typeInto('Passphrase', IMPORT_PASSPHRASE);
  await dialogButton('Import');
  await dialogGone();
  await waitUntil('the imported key', async () => ((await rowDetail('OpenPGP key')) ?? '').startsWith('Fingerprint'));
  if (await value(`document.body.innerHTML.includes(${JSON.stringify(KEY_TEXT)})`)) failures.push('the secret key text is in the page');

  // The secrets are in no page storage, clipboard line, app log or printed line.
  const stored = await value(`JSON.stringify([localStorage, sessionStorage].map((s) => Object.entries(s)))`);
  const where = {
    'page storage': stored,
    clipboard: readFileSync(clipboardLog, 'utf8'),
    'what this check printed': printed.join('\n'),
  };
  await app.close();
  where['app log'] = readFileSync(appLog, 'utf8');
  const driverLog = join(work, 'driver.log');
  if (existsSync(driverLog)) where['driver log'] = readFileSync(driverLog, 'utf8');
  say(JSON.stringify({ checked: Object.fromEntries(Object.entries(where).map(([name, text]) => [name, text.length])) }));
  if (where['app log'].length < 200) failures.push('the app log is nearly empty: the wrapper did not capture it');
  for (const [name, text] of Object.entries(where)) {
    for (const secret of SECRETS) if (text.includes(secret)) failures.push(`a secret is in the ${name}`);
  }
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: OpenPGP group: generate (empty and mismatch refused), export, sign, remove (cancel then remove), import; no secret in page, clipboard, app log or e2e logs');
