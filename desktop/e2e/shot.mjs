// Saves a screenshot of the real app window (WebDriver capture of the
// webview) to the path given. Run with run-e2e.sh shot.mjs OUT.png.
import { writeFileSync } from 'node:fs';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, , out] = process.argv.slice(2);
const app = await openApp(application);
try {
  await waitUntil('the open mail', () => app.run("return Boolean(document.querySelector('iframe.mail-frame'))"), 30_000);
  await pause(1500);
  writeFileSync(out, Buffer.from(await app.screenshot(), 'base64'));
  console.log('saved', out);
} finally {
  await app.close();
}
