// Replies to and forwards every hostile mock mail in the real app, with remote
// images blocked, and checks that nothing reached the request counter, no
// dialog opened, the window did not navigate, and the editor holds nothing
// active (no script, handler, remote picture or frame). A positive control
// at the end loads the control mail's picture and checks the counter sees it.
// Run with ALCEDO_MOCK=hostile ALCEDO_MOCK_TRACKER=https://127.0.0.1:18443
// through run-e2e.sh (see run-commands.sh).
import { readFileSync } from 'node:fs';

import { openApp, pause, waitUntil } from './webdriver.mjs';

const CONTROL_SUBJECT = 'Control: one remote image';
/** The ten hostile cases and the mail naming the account's photo. */
const HOSTILE_COUNT = 11;
const ARROW_DOWN = '';
const CONTROL = '';
const RELEASE = '';
const [application, counterLog] = process.argv.slice(2);

const hits = () => readFileSync(counterLog, 'utf8').split('\n').filter(Boolean);

const app = await openApp(application);
const value = (script) => app.run(`return ${script}`);
const readerState = () =>
  app.run(`const frame = document.querySelector('iframe.mail-frame');
           const subject = document.querySelector('.reader-subject')?.textContent ?? null;
           return frame ? { subject, src: frame.src } : null;`);
const composerShown = (what) => waitUntil(what, () => value(`Boolean(document.querySelector('.composer:not([hidden])'))`));

/** What the editor or the plain body holds: tags and attributes only for the HTML form. */
const editorMarkup = async () => {
  const frame = await app.find('css selector', 'iframe.editor-frame').catch(() => null);
  if (frame) {
    await app.frame(frame);
    try {
      return await value(`document.getElementById('editor')?.innerHTML ?? ''`);
    } finally {
      await app.topFrame();
    }
  }
  return await value(`document.querySelector('textarea[aria-label="Message body"]')?.value ?? ''`);
};
const DANGER = [/<script/i, /<iframe/i, /<object/i, /<embed/i, /<link/i, /<style/i, /\son\w+\s*=/i, /javascript:/i, /\ssrcset\s*=/i, /<img[^>]*\ssrc="(?!data:)/i, /url\(/i];

const failures = [];
const opened = [];
const discard = async () => {
  await app.click(await app.find('css selector', '.composer [aria-label="Discard Draft"]'));
  // A message with something in it asks first; an empty one closes at once.
  await waitUntil(
    'the composer to close or ask',
    () => value(`document.querySelector('.composer') === null || Boolean(document.querySelector('.dialog-buttons .destructive'))`),
  );
  if ((await value(`document.querySelector('.composer') === null`)) === false) {
    await app.click(await app.find('css selector', '.dialog-buttons .destructive'));
  }
  await waitUntil('the composer to close', () => value(`document.querySelector('.composer') === null`));
};
try {
  await waitUntil('the first mail', readerState, 20_000);
  const startUrl = await app.url();
  await waitUntil('the first row', () => app.run("return document.querySelector('.row')?.getAttribute('aria-selected')"));
  const list = await app.find('css selector', '.list-scroll');
  let previous = null;
  for (let step = 0; step <= HOSTILE_COUNT; step++) {
    await app.run("document.querySelector('.list-scroll').focus()");
    const state = await waitUntil('a new mail body', async () => {
      const current = await readerState();
      return current && current.src !== previous?.src ? current : null;
    });
    await pause(1000);
    opened.push(state.subject);
    if (state.subject === CONTROL_SUBJECT) break;

    for (const kind of ['reply', 'forward']) {
      if (kind === 'reply') {
        await app.type(list, `${CONTROL}r${RELEASE}`);
      } else {
        await app.click(await app.find('xpath', "//div[@role='toolbar']//button[normalize-space()='Forward']"));
      }
      await composerShown(`the ${kind} of ${state.subject}`);
      // The quote is in by the time the body holds the mail's words.
      const markup = await waitUntil(`the ${kind} body of ${state.subject}`, async () => {
        const html = await editorMarkup().catch(() => '');
        return /wrote:|Forwarded message/.test(html) ? html : null;
      });
      await pause(1000);
      for (const pattern of DANGER) {
        if (pattern.test(markup)) failures.push(`${kind} of ${state.subject}: ${pattern} in the editor`);
      }
      if (await app.alertOpen()) failures.push(`dialog opened on the ${kind} of ${state.subject}`);
      await discard();
    }
    previous = state;
    await app.run("document.querySelector('.list-scroll').focus()");
    await app.type(list, ARROW_DOWN);
  }
  const hostile = opened.filter((subject) => subject !== CONTROL_SUBJECT).length;
  if (hostile !== HOSTILE_COUNT) failures.push(`replied to ${hostile} hostile mails, expected ${HOSTILE_COUNT}`);
  if (opened.at(-1) !== CONTROL_SUBJECT) failures.push('never reached the control mail');
  const blockedHits = hits();
  if (blockedHits.length > 0) failures.push(`requests with images blocked: ${blockedHits.join(', ')}`);
  const url = await app.url();
  if (url !== startUrl) failures.push(`window navigated to ${url}`);
  const windows = (await app.windows()).length;
  if (windows !== 1) failures.push(`${windows} windows open`);

  // Replying to the control mail must not fetch its picture either.
  await app.type(list, `${CONTROL}r${RELEASE}`);
  await composerShown('the reply to the control mail');
  await pause(1500);
  if (hits().length > 0) failures.push(`the reply to the control mail fetched ${hits().join(', ')}`);
  await discard();

  // Positive control: the counter does see the picture once the reader loads it.
  // A narrow window wraps the toolbar, which can push the banner under the
  // status bar: bring the button into view first.
  const loadImages = await app.find('xpath', "//button[normalize-space()='Load remote images']");
  await app.run(`[...document.querySelectorAll('button')]
    .find((button) => button.textContent.trim() === 'Load remote images')
    .scrollIntoView({ block: 'center' })`);
  await app.click(loadImages);
  const controlHits = await waitUntil('the control image request', () => (hits().length > 0 ? hits() : null)).catch(() => []);
  if (controlHits.length === 0) failures.push('positive control: the counter saw no request after loading images');
  console.log(JSON.stringify({ opened, blockedHits: blockedHits.length, controlHits, windows }, null, 2));
} finally {
  await app.close();
}
if (failures.length > 0) {
  console.error('FAILED:\n- ' + failures.join('\n- '));
  process.exit(1);
}
console.log(`PASSED: reply and forward of ${HOSTILE_COUNT} hostile mails, 0 requests; control request seen.`);
