// Opens every hostile mock mail in the real app with remote images blocked
// and checks that nothing reached the request counter, no dialog opened and
// the window did not navigate. One of them names the account's chip photo on
// the mail origin (review finding 6): none of its pictures may load in the
// mail frame, while the app's own chip shows the photo. Then, as a positive
// control, loads the remote image of the control mail and checks the counter
// does see that request.
// Run with run-hostile.sh.
import { readFileSync } from 'node:fs';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const CONTROL_SUBJECT = 'Control: one remote image';
const PHOTO_SUBJECT = 'Hostile: account-photo';
/** The ten hostile cases and the photo probe. */
const HOSTILE_COUNT = 11;
const ARROW_DOWN = '';
const [application, counterLog] = process.argv.slice(2);

/** Requests the counter saw so far. */
const hits = () => readFileSync(counterLog, 'utf8').split('\n').filter(Boolean);

const app = await openApp(application);
/** Subject and frame address of the open mail, once its body has loaded. */
const readerState = () =>
  app.run(`const frame = document.querySelector('iframe.mail-frame');
           const subject = document.querySelector('.reader-subject')?.textContent ?? null;
           return frame ? { subject, src: frame.src } : null;`);

/** The pictures in the open mail's frame, read inside the frame. */
async function framePictures() {
  await app.frame(await app.find('css selector', 'iframe.mail-frame'));
  try {
    return await app.run(`return [...document.images].map((image) => ({
      src: image.getAttribute('src'),
      loaded: image.complete && image.naturalWidth > 0,
    }))`);
  } finally {
    await app.topFrame();
  }
}

const failures = [];
const opened = [];
let photoProbe = null;
try {
  await waitUntil('the first mail', readerState, 20_000);
  const startUrl = await app.url();
  // The rows are fetched on their own, so the mail can show before they do.
  const first = await waitUntil('the first row', () =>
    app.run("return document.querySelector('.row')?.getAttribute('aria-selected')"),
  );
  if (first !== 'true') failures.push('the newest mail was not the one open at start');
  // Focus without clicking: a click would open whichever row it lands on.
  const list = await app.find('css selector', '.list-scroll');
  await app.run("document.querySelector('.list-scroll').focus()");
  let previous = null;
  for (let step = 0; step <= HOSTILE_COUNT; step++) {
    const state = await waitUntil('a new mail body', async () => {
      const current = await readerState();
      return current && current.src !== previous?.src ? current : null;
    });
    // Let the frame load everything it is going to try to load.
    await pause(1500);
    opened.push(state.subject);
    console.log(`opened: ${state.subject}`);
    if (await app.alertOpen()) failures.push(`dialog opened on ${state.subject}`);
    if (state.subject === CONTROL_SUBJECT) break;
    previous = state;
    await app.type(list, ARROW_DOWN);
  }
  const hostile = opened.filter((subject) => subject !== CONTROL_SUBJECT).length;
  if (hostile !== HOSTILE_COUNT) failures.push(`opened ${hostile} hostile mails, expected ${HOSTILE_COUNT}`);
  if (opened.at(-1) !== CONTROL_SUBJECT) failures.push('never reached the control mail');
  const blockedHits = hits();
  if (blockedHits.length > 0) failures.push(`requests with images blocked: ${blockedHits.join(', ')}`);
  // Positive control: the app's own chip, whose address carries the run's
  // key, does show the account's photo.
  const chip = await app.run(`const image = document.querySelector('img.avatar-photo');
    return image ? { keyed: /[?&]k=[0-9a-f]{32}$/.test(image.getAttribute('src')), loaded: image.complete && image.naturalWidth > 0 } : null;`);
  if (!chip?.keyed || !chip.loaded) failures.push(`positive control: the account chip's photo ${JSON.stringify(chip)}`);
  const url = await app.url();
  if (url !== startUrl) failures.push(`window navigated to ${url}`);
  const windows = (await app.windows()).length;
  if (windows !== 1) failures.push(`${windows} windows open`);

  // Positive control: the counter must see the control mail's image once
  // remote images are loaded for it.
  // A narrow window wraps the toolbar, which can push the banner under the
  // status bar: bring the button into view first.
  const loadImages = await app.find('xpath', "//button[normalize-space()='Load remote images']");
  await app.run(`[...document.querySelectorAll('button')]
    .find((button) => button.textContent.trim() === 'Load remote images')
    .scrollIntoView({ block: 'center' })`);
  await app.click(loadImages);
  const controlHits = await waitUntil('the control image request', () => (hits().length > 0 ? hits() : null)).catch(
    () => [],
  );
  if (controlHits.length === 0) failures.push('positive control: the counter saw no request after loading images');

  // Last, as reading inside a frame leaves the list's arrow keys dead: the
  // mail that names the account's photo loads none of its pictures.
  await app.click(await app.find('xpath', `//*[contains(@class, 'row')][.//*[normalize-space()='${PHOTO_SUBJECT}']]`));
  await waitUntil('the photo probe mail', async () => (await readerState())?.subject === PHOTO_SUBJECT);
  await pause(1500);
  photoProbe = await framePictures();
  if (!photoProbe || photoProbe.length === 0) failures.push('the photo probe mail showed no picture to check');
  else if (photoProbe.some((picture) => picture.loaded))
    failures.push(`the mail loaded the account's photo: ${JSON.stringify(photoProbe.filter((p) => p.loaded))}`);
  console.log(JSON.stringify({ opened, blockedHits: blockedHits.length, controlHits, windows, url, photoProbe, chip }, null, 2));
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log(`PASSED: ${HOSTILE_COUNT} hostile mails, 0 requests, no photo in the mail; chip photo and control request seen.`);
