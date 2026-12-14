// Phase 7.5: the OpenPGP banner and its details in the real app, on the extras
// demo (ALCEDO_MOCK=extras e2e/headless.sh e2e/run-e2e.sh pgp-reader.mjs).
// The check of each mail is the mock's, answered by Rust with GNOME's words;
// nothing real is verified or fetched.
//  1. A signed mail: "Signed by ... The signature is valid." with Show details.
//     Details opens "OpenPGP Details" (verdict, signer, fingerprint); Escape
//     closes it with the banner still there.
//  2. An encrypted and signed mail names both.
//  3. A bad signature is a warning with no Show details.
//  4. A plain mail has no banner.
//  5. A key offered by Autocrypt is the whole banner, with Use key; Use key
//     takes it and the banner goes (the mock's engine took the key).
// The signer and fingerprint are drawn as text, so nothing in them can act.
import { pause, openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const app = await openApp(application);
const failures = [];
const check = (what, ok, detail) => {
  if (!ok) failures.push(`${what}: ${JSON.stringify(detail)}`);
};
try {
  const value = (expression) => app.run(`return ${expression}`);
  const text = (selector) => value(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? ''`);
  const banner = () => text('.pgp-banner-title');
  const hasBanner = () => value(`Boolean(document.querySelector('.pgp-banner'))`);
  const isWarning = () => value(`document.querySelector('.pgp-banner')?.classList.contains('warning') ?? null`);
  const buttons = () => value(`[...document.querySelectorAll('.pgp-banner button')].map((b) => b.textContent.trim())`);
  const dialog = () => value(`document.querySelector('[role=alertdialog]')?.innerText ?? ''`);
  const press = (key) =>
    app.request('POST', '/actions', {
      actions: [{ type: 'key', id: 'keyboard', actions: [{ type: 'keyDown', value: key }, { type: 'keyUp', value: key }] }],
    });

  async function openMail(title) {
    // The list holds only the rows near the window: scroll it until the mail is drawn.
    for (let step = 0; step < 40; step += 1) {
      const drawn = await value(`[...document.querySelectorAll('.row .subject-line')].some((r) => r.textContent === ${JSON.stringify(title)})`);
      if (drawn) break;
      await app.run(`let box = document.querySelector('.row'); while (box && box.scrollHeight <= box.clientHeight + 1) box = box.parentElement;
        if (box) box.scrollTop = ${step} < 20 ? box.scrollTop + 250 : 0;`);
      await pause(150);
    }
    const row = await waitUntil(`the row "${title}"`, () =>
      app.find('xpath', `//*[contains(@class, 'row')][.//*[normalize-space()='${title}']]`).catch(() => null),
    30_000).catch(async (error) => {
      throw new Error(`${error.message}; rows: ${JSON.stringify(await value(`[...document.querySelectorAll('.row .subject-line')].map((r) => r.textContent)`))}`);
    });
    await app.run(`document.querySelectorAll('.row').forEach((r) => {
      if (r.textContent.includes(${JSON.stringify(title)})) r.scrollIntoView({ block: 'center' });
    })`);
    await app.click(row);
    await waitUntil(`the mail "${title}"`, async () => (await text('.reader-subject')) === title);
    await pause(600);
  }

  // 1. Signed.
  await openMail('Welcome to Alcedo mock mode');
  await waitUntil('the banner', hasBanner);
  const signed = await banner();
  console.log(JSON.stringify({ signed, buttons: await buttons() }));
  check('signed banner', signed === 'Signed by jordan@example.com. The signature is valid.', signed);
  check('signed is not a warning', (await isWarning()) === false, await isWarning());
  check('signed buttons', (await buttons()).join() === 'Show details', await buttons());
  await app.click(await app.find('css selector', '.pgp-banner-details'));
  await waitUntil('the details', async () => (await dialog()).startsWith('OpenPGP Details'));
  const details = await dialog();
  console.log(JSON.stringify({ details: details.replace(/\n+/g, ' | ') }));
  for (const part of ['Verdict', 'Valid signature', 'Signer', 'jordan@example.com', 'Fingerprint', '5160 e551 60e5 5160 e551 60e5 5160 e551 60e5 5160', 'Close'])
    check(`details hold ${part}`, details.includes(part), details);
  check('Close has the keyboard', await value(`document.activeElement?.textContent.trim() === 'Close'`), 'elsewhere');
  await press(''); // Escape
  await waitUntil('the details to close', async () => !(await dialog()));
  check('the banner stays after the details close', await hasBanner(), 'gone');
  await app.click(await app.find('css selector', '.pgp-banner-details'));
  await waitUntil('the details again', async () => (await dialog()).startsWith('OpenPGP Details'));
  await app.click(await app.find('xpath', `//*[@role='alertdialog']//button[normalize-space()='Close']`));
  await waitUntil('Close to work', async () => !(await dialog()));

  // 2. Encrypted and signed.
  await openMail('Fwd: Conference registration');
  await waitUntil('its banner', async () => (await banner()).startsWith('This message is encrypted'));
  check('encrypted banner', (await banner()) === 'This message is encrypted and signed by sam@client.org. The signature is valid.', await banner());

  // 3. A bad signature: a warning, nothing to detail.
  await openMail('Quarterly numbers (signed)');
  await waitUntil('its banner', async () => (await banner()).includes('not valid'));
  check('bad signature banner', (await banner()) === 'This message is signed, but the signature is not valid.', await banner());
  check('bad signature is a warning', (await isWarning()) === true, await isWarning());
  check('bad signature has no buttons', (await buttons()).length === 0, await buttons());

  // 4. Plain.
  await openMail('Your verification code');
  await waitUntil('the banner to go', async () => !(await hasBanner()));

  // 5. An offered key.
  await openMail('Quick question about the API');
  await waitUntil('the offer', async () => (await banner()).includes('Autocrypt'));
  check('the offer', (await banner()) === 'hr@company.io shared an OpenPGP key via Autocrypt.', await banner());
  check('the offer has Use key only', (await buttons()).join() === 'Use key', await buttons());
  await app.click(await app.find('css selector', '.pgp-banner-accept'));
  await waitUntil('the offer to be taken', async () => !(await hasBanner()));
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log('PASSED: signed, encrypted, bad-signature and plain banners with GNOME words; details open and close; an Autocrypt offer is taken with Use key');
