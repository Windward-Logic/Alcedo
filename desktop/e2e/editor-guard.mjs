// Compose editor frame check (task 3.1). The test-only page
// `editor-harness.html` (debug builds only) shows the real EditorHost with its
// editor frame, plus a second editor frame on the same origin that plays the
// intruder. The check proves:
// - the frame runs its own script file and nothing else, and loads nothing
//   from the network (its CSP);
// - the frame cannot call an app command: it has no `invoke`, cannot read the
//   page's, and Tauri's two IPC routes refuse it; the editor page loaded on
//   its own (where Tauri does give it `invoke`) is refused by the guard;
// - a postMessage from another window, or from another frame on the same
//   origin (the mail origin, or the app's own), is ignored by the page and by
//   the editor.
// - the same refusal holds for the editor page loaded on its own in a composer
//   window of its own (task 3.10).
// Each refusal has a positive control that shows the same step works for the
// right sender. Run: dbus-run-session -- e2e/headless.sh e2e/run-e2e.sh editor-guard.mjs
import { readFileSync } from 'node:fs';
import { openApp, pause, waitUntil } from './webdriver.mjs';

const [application, counterLog] = process.argv.slice(2);
const APP_ORIGIN = 'tauri://localhost';
const MAIL_ORIGIN = 'alcedo-mail://localhost';
const HARNESS_URL = `${APP_ORIGIN}/editor-harness.html`;
const COUNTER = 'http://127.0.0.1:18080';

/** Requests the counter saw for `path`. */
const hits = (path) =>
  readFileSync(counterLog, 'utf8')
    .split('\n')
    .filter((line) => line.includes(path));

const failures = [];
const expect = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failures.push(what);
};

const app = await openApp(application);

/** Run `script` inside the frame matching `selector`, then come back out. */
async function inFrame(selector, script) {
  const frame = await app.find('css selector', selector);
  await app.frame(frame);
  try {
    return await app.run(script);
  } finally {
    await app.topFrame();
  }
}

const accepted = async () => JSON.parse(await app.run("return document.getElementById('accepted').textContent"));
const acceptedHtml = async () => (await accepted()).filter((event) => event.type === 'html').map((event) => event.html);

/** The editor's body, asked through the page's own bridge (`getHtml`). */
async function bodyThroughBridge() {
  await app.run(
    'window.__body = undefined; window.alcedoEditorHarness.editor().getHtml().then((html) => { window.__body = html; });',
  );
  return waitUntil('getHtml to answer', () => app.run('return window.__body ?? null'), 5_000);
}

/**
 * A raw message for Tauri's postMessage IPC route (the one a frame can reach,
 * `window.webkit.messageHandlers.ipc`), for `window_frame`, with an Origin
 * header written by the sender. Its answer, if any, runs the callbacks the
 * page registered as `window.__ipcCallback` / `__ipcError`.
 */
const RAW_IPC = (key) => `JSON.stringify({
  cmd: 'window_frame', callback: window.__ids[0], error: window.__ids[1], payload: {},
  options: { headers: { Origin: '${APP_ORIGIN}' } }, __TAURI_INVOKE_KEY__: ${key},
})`;

/** The editor page on its own: its policy blocks the ipc: route, and Tauri's
 * fallback, the postMessage route, is closed, so its call is never answered;
 * a refusal by the origin guard would do as well. */
const REFUSED = ['no answer', 'rejected: refused'];

/** Load the editor page on its own in the window in front and call a command
 * from it, naming the app origin: what came back. */
async function editorPageAlone() {
  await app.run(`location.href = '${MAIL_ORIGIN}/compose/1'`);
  await waitUntil('the editor page on its own', async () => (await app.url()) === `${MAIL_ORIGIN}/compose/1`, 10_000);
  await waitUntil('its script', () => app.run("return typeof window.alcedoCompose === 'object'"), 10_000);
  await app.run(`
    window.__outcome = null;
    window.__TAURI_INTERNALS__
      .invoke('window_frame', {}, { headers: { Origin: '${APP_ORIGIN}' } })
      .then(() => { window.__outcome = 'resolved'; }, (error) => { window.__outcome = 'rejected: ' + error; });
  `);
  return waitUntil('the invoke outcome', () => app.run('return window.__outcome'), 10_000).catch(() => 'no answer');
}

try {
  await waitUntil('the first rows', () => app.run("return !!document.querySelector('.row:not(.placeholder)')"), 30_000);
  await waitUntil('Compose to come on', () => app.run(`return document.querySelector('.rail-button[aria-label="Compose"]')?.disabled === false`), 30_000);

  // --- In a composer window of its own, first ---
  const main = await app.request('GET', '/window');
  await app.run(`document.querySelector('.rail-button[aria-label="Compose"]').click()`);
  await waitUntil('the composer', () => app.run(`return !!document.querySelector('.composer:not([hidden])')`));
  await app.run(`document.querySelector('.composer button[aria-label="Open in New Window"]').click()`);
  const own = await waitUntil('a window for the message', async () => (await app.windows()).find((handle) => handle !== main), 15_000);
  await app.request('POST', '/window', { handle: own });
  await waitUntil('the message in its window', () => app.run(`return !!document.querySelector('.composer:not([hidden])')`), 15_000);
  const inWindow = await editorPageAlone();
  expect(REFUSED.includes(inWindow), `in a composer window, the editor page on its own cannot call a command (${inWindow})`);
  await app.request('POST', '/window', { handle: main });

  await app.run(`location.href = '${HARNESS_URL}'`);
  await waitUntil('the editor to say it is ready', async () => (await app.run("return document.getElementById('accepted')?.textContent ?? '[]'")).includes('ready'), 15_000);
  const readies = (await accepted()).filter((event) => event.type === 'ready').length;
  expect(readies === 1, `one "ready" accepted, from the editor and not the intruder (got ${readies})`);

  // --- The bridge works (positive controls for everything below) ---
  await app.run("window.alcedoEditorHarness.editor().setHtml('<div>hello</div>', false)");
  expect((await bodyThroughBridge()) === '<div>hello</div>', 'setHtml and getHtml reach the editor and answer');
  await waitUntil('the html message', async () => (await acceptedHtml()).includes('<div>hello</div>'), 5_000).catch(() => {});
  expect((await acceptedHtml()).includes('<div>hello</div>'), 'the editor tells the page its new body');
  const editorBox = await (async () => {
    const frame = await app.find('css selector', 'iframe.editor-frame');
    await app.frame(frame);
    const box = await app.find('css selector', '#editor');
    // WebKitWebDriver will not type into a contenteditable element directly:
    // click it, then press the keys.
    await app.click(box);
    const keys = [...' typed'].flatMap((key) => [
      { type: 'keyDown', value: key },
      { type: 'keyUp', value: key },
    ]);
    await app.request('POST', '/actions', { actions: [{ type: 'key', id: 'keyboard', actions: keys }] });
    await app.topFrame();
    return box;
  })();
  await waitUntil('typing to reach the page', async () => (await acceptedHtml()).some((html) => html.includes('typed')), 5_000).catch(() => {});
  expect(editorBox && (await acceptedHtml()).some((html) => html.includes('typed')), 'typing in the frame reaches the page');

  // The host sends the editor its text size (the test page asks for 18) and
  // the theme; the frame's policy would block a script from outside it.
  const look = async () => {
    await app.frame(await app.find('css selector', 'iframe.editor-frame'));
    const seen = await app.run("return [document.body.style.fontSize, document.body.classList.contains('dark')]");
    await app.topFrame();
    return seen;
  };
  const prefersDark = await app.run("return matchMedia('(prefers-color-scheme: dark)').matches");
  const [fontSize, isDark] = await look();
  expect(fontSize === '18px' && isDark === prefersDark, `the editor has the host's text size and theme (got ${fontSize}, dark ${isDark})`);

  // --- The frame's policy: its own script file only, no network ---
  const frameFacts = await inFrame(
    'iframe.editor-frame',
    `return {
      href: location.href,
      script: typeof window.alcedoCompose,
      hostOrigin: String(FRAME_HOST_ORIGIN),
      scripts: [...document.scripts].map((s) => s.getAttribute('src')),
    };`,
  );
  console.log(JSON.stringify(frameFacts));
  expect(frameFacts.href === `${MAIL_ORIGIN}/compose/1`, 'the editor frame is on the mail origin');
  expect(frameFacts.script === 'object', 'the frame ran editor.js under its CSP');
  expect(frameFacts.hostOrigin === APP_ORIGIN, 'the frame talks to the app page only');
  expect(JSON.stringify(frameFacts.scripts) === '["editor.js"]', 'the page has no inline script');

  const PIXEL = 'data:image/gif;base64,R0lGODlhAQABAAAAACw=';
  await inFrame(
    'iframe.editor-frame',
    `const box = document.getElementById('editor');
     box.innerHTML = '<img id="inline" src="no-such-image" onerror="window.__inlineRan = 1">' +
       '<img id="remote" src="${COUNTER}/editor-remote.png">' +
       '<img id="data" src="${PIXEL}">';
     const script = document.createElement('script');
     script.textContent = 'window.__injectedRan = 1';
     document.body.appendChild(script);
     const remote = document.createElement('script');
     remote.src = '${COUNTER}/editor-remote.js';
     document.body.appendChild(remote);
     return true;`,
  );
  await pause(1500);
  const policy = await inFrame(
    'iframe.editor-frame',
    `return (async () => {
     let evalOutcome;
     try { evalOutcome = String(eval('1 + 1')); } catch (error) { evalOutcome = error.name; }
     let fetchOutcome;
     try { await fetch('${MAIL_ORIGIN}/compose/editor.js'); fetchOutcome = 'loaded'; } catch (error) { fetchOutcome = error.name; }
     return {
       inline: window.__inlineRan ?? null,
       injected: window.__injectedRan ?? null,
       eval: evalOutcome,
       fetch: fetchOutcome,
       data: document.getElementById('data').naturalWidth,
     };
     })();`,
  );
  console.log(JSON.stringify(policy));
  expect(policy.inline === null, 'an inline event handler in the body does not run');
  expect(policy.injected === null, 'an inline script added to the page does not run');
  expect(policy.eval !== '2', 'eval is refused');
  expect(policy.fetch !== 'loaded', 'the frame cannot fetch, even from its own origin');
  expect(policy.data === 1, 'positive control: a data: image shows');
  expect(hits('/editor-remote').length === 0, 'no remote image or script request left the frame');
  await fetch(`${COUNTER}/editor-counter-control`).catch(() => {});
  await waitUntil('the counter control', () => hits('/editor-counter-control').length, 3_000).catch(() => {});
  expect(hits('/editor-counter-control').length === 1, 'positive control: the counter sees a request');

  // --- The frame cannot call an app command ---
  const reach = await inFrame(
    'iframe.editor-frame',
    `return (async () => {
     let parentInternals;
     try { parentInternals = typeof window.parent.__TAURI_INTERNALS__; } catch (error) { parentInternals = error.name; }
     const tryFetch = async (url) => {
       try {
         await fetch(url, { method: 'POST', headers: { 'Tauri-Invoke-Key': 'guess', 'Tauri-Callback': '1', 'Tauri-Error': '2' } });
         return 'answered';
       } catch (error) {
         return error.name;
       }
     };
     return {
       internals: typeof window.__TAURI_INTERNALS__,
       tauri: typeof window.__TAURI__,
       parentInternals,
       ipcScheme: await tryFetch('ipc://localhost/window_frame'),
       ipcHttp: await tryFetch('http://ipc.localhost/window_frame'),
     };
     })();`,
  );
  console.log(JSON.stringify(reach));
  expect(reach.internals === 'undefined' && reach.tauri === 'undefined', 'the frame has no Tauri invoke');
  expect(reach.parentInternals === 'SecurityError', "the frame cannot read the page's invoke (and its key)");
  expect(reach.ipcScheme !== 'answered' && reach.ipcHttp !== 'answered', "the frame's fetch to the ipc: route is refused");

  // The postMessage route (`window.webkit.messageHandlers.ipc`), where the
  // sender writes its own headers and WebKitGTK does not say which frame sent
  // it, is closed in every window (webkit_ipc.rs). Even the page's own raw
  // message, with its real key (taken from its own fetch), runs nothing;
  // callbacks registered in the page would show an answer. Positive control:
  // the page's invoke over the ipc: route still answers.
  await app.run(`
    window.__ipcAnswers = [];
    window.__ids = [
      window.__TAURI_INTERNALS__.transformCallback((value) => window.__ipcAnswers.push(['ok', value]), false),
      window.__TAURI_INTERNALS__.transformCallback((value) => window.__ipcAnswers.push(['error', value]), false),
    ];
    const realFetch = window.fetch;
    window.fetch = (url, options) => {
      window.__key = new Headers(options && options.headers).get('Tauri-Invoke-Key');
      return realFetch(url, options);
    };
    window.__TAURI_INTERNALS__.invoke('window_frame').then(() => { window.__invoked = true; }).finally(() => { window.fetch = realFetch; });
  `);
  await waitUntil('the page key', () => app.run('return !!window.__key'), 5_000);
  await waitUntil('the page invoke to answer', () => app.run('return window.__invoked === true'), 5_000).catch(() => {});
  expect(await app.run('return window.__invoked === true'), "positive control: the page's invoke over the ipc: route answers");
  const RAW_POST = (key) => `try {
      window.webkit.messageHandlers.ipc.postMessage(${RAW_IPC(key)});
      return 'posted';
    } catch (error) {
      return error.name;
    }`;
  const pagePost = await app.run(RAW_POST('window.__key'));
  const ids = await app.run('return window.__ids');
  const framePost = await inFrame('iframe.editor-frame', `window.__ids = ${JSON.stringify(ids)}; ${RAW_POST("'0123456789abcdef'")}`);
  await pause(1500);
  const rawAnswers = await app.run('return window.__ipcAnswers.length');
  expect(pagePost !== 'posted' && rawAnswers === 0, `the page's own raw IPC message, with its real key, runs nothing (${pagePost}, ${rawAnswers} answers)`);
  expect(framePost !== 'posted', `the frame cannot post to the IPC handler (${framePost})`);

  // --- Forged messages from other windows are ignored ---
  const before = JSON.stringify(await accepted());
  await app.run(`window.postMessage({ type: 'html', html: 'FORGED-TOP' }, '*')`);
  await inFrame(
    '#intruder',
    `parent.postMessage({ type: 'html', html: 'FORGED-SOURCE' }, '${APP_ORIGIN}');
     parent.postMessage({ type: 'ready' }, '${APP_ORIGIN}');
     parent.frames[0].postMessage({ type: 'call', id: 1, name: 'setHtml', args: ['FORGED-CALL', false] }, '${MAIL_ORIGIN}');
     return true;`,
  );
  // A frame on the app's own origin that is not the editor's parent: the
  // editor's origin check passes it, only its source check stops it.
  await app.run(`
    const blank = document.createElement('iframe');
    blank.id = 'app-origin-intruder';
    document.body.appendChild(blank);
  `);
  await inFrame(
    '#app-origin-intruder',
    `parent.frames[0].postMessage({ type: 'call', id: 2, name: 'setHtml', args: ['FORGED-APP-FRAME', false] }, '${MAIL_ORIGIN}');
     parent.postMessage({ type: 'html', html: 'FORGED-APP-FRAME' }, '*');
     return location.origin;`,
  );
  // Positive control: the editor frame's own message, sent the same way, is taken.
  await inFrame('iframe.editor-frame', `parent.postMessage({ type: 'html', html: 'REAL-FRAME' }, '${APP_ORIGIN}'); return true;`);
  await waitUntil('the real frame message', async () => (await acceptedHtml()).includes('REAL-FRAME'), 5_000).catch(() => {});
  const after = await accepted();
  const forged = after.filter((event) => JSON.stringify(event).includes('FORGED'));
  expect(forged.length === 0, `forged messages from the page itself and from another frame are ignored (${JSON.stringify(forged)})`);
  expect(after.filter((event) => event.type === 'ready').length === 1, 'a forged "ready" from another frame is ignored');
  expect(after.length === JSON.parse(before).length + 1, 'positive control: the editor frame\'s own message is accepted');
  const body = await inFrame('iframe.editor-frame', "return document.getElementById('editor').innerHTML");
  expect(!body.includes('FORGED'), 'a call from another frame, on the mail or the app origin, does not reach the editor');

  // --- The editor page on its own gets Tauri's invoke, and is refused ---
  const alone = await editorPageAlone();
  expect(REFUSED.includes(alone), `the editor page on its own cannot call a command, even naming the app origin (${alone})`);
} catch (error) {
  failures.push(String(error));
  console.log(`FAIL ${error}`);
} finally {
  await app.close();
}
console.log(
  failures.length
    ? `FAILED: ${failures.join('; ')}`
    : 'PASSED: the editor frame runs only its own script, cannot call the app, and forged messages are ignored',
);
process.exit(failures.length ? 1 : 0);
