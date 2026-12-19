// The app's language in the real app on mock data (task 8.3). One language
// decision comes from Rust (Snapshot.ui_language) and both halves of the text
// must follow it: the page's own text (the catalogue in desktop/src/i18n) and the
// engine's (Rust, GNOME's alcedo.mo).
//
// The language is the app process's own locale, never the system's:
//   German:  ALCEDO_MOCK=1 LANG=en_US.UTF-8 LANGUAGE=de ALCEDO_LOCALEDIR=<dir> \
//              e2e/headless.sh e2e/run-e2e.sh i18n.mjs
//            where <dir> is `python3 scripts/i18n.py compile <dir under target/>`.
//            (This machine has no de_DE locale; en_US with LANGUAGE=de is German.)
//   English: the same without LANG, LANGUAGE and ALCEDO_LOCALEDIR.
// It checks the "Message Options" button's label (page text), the Main Menu
// button's label (engine text).
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const german = process.env.LANGUAGE === 'de' && Boolean(process.env.ALCEDO_LOCALEDIR);
const expected = german
  ? { options: 'Nachrichtenoptionen', menu: 'Hauptmenü', language: 'de' }
  : { options: 'Message Options', menu: 'Main Menu', language: 'en' };

const app = await openApp(application);
try {
  const value = (script) => app.run(`return ${script}`);
  await waitUntil('the first list', () => value(`Boolean(document.querySelector('.row:not(.placeholder)'))`), 30_000);

  // Page text: the options button of the message open at start.
  const options = await waitUntil('the options button', () => value(`document.querySelector('.reader-options-button')?.getAttribute('aria-label') ?? null`), 30_000);
  // Engine text: a label Rust sends.
  const menu = await value(`document.querySelector('button[aria-label="${expected.menu}"]')?.getAttribute('aria-label') ?? null`);
  const menuAny = menu ?? (await value(`[...document.querySelectorAll('button[aria-label]')].map((b) => b.getAttribute('aria-label')).join('|')`));

  const failures = [];
  if (options !== expected.options) failures.push(`page text: "${options}", wanted "${expected.options}"`);
  if (menu !== expected.menu) failures.push(`engine text: no "${expected.menu}" button among: ${menuAny}`);
  console.log(JSON.stringify({ mode: expected.language, options, menu }));
  if (failures.length) throw new Error(failures.join('; '));
} finally {
  await app.close();
}
console.log(`i18n: ok (${expected.language})`);
