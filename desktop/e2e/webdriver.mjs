// A small WebDriver client for the end-to-end checks (tauri-driver on 4444).
const DRIVER = 'http://127.0.0.1:4444';

async function wd(method, path, body) {
  const response = await fetch(DRIVER + path, {
    method,
    headers: { 'Content-Type': 'application/json' },
    body: body ? JSON.stringify(body) : undefined,
  });
  const json = await response.json();
  if (json.value && json.value.error) throw new Error(`${path}: ${json.value.error} ${json.value.message ?? ''}`);
  return json.value;
}

const elementId = (element) => Object.values(element)[0];
const ELEMENT_KEY = 'element-6066-11e4-a52e-4f735466cecf';
const SHIFT = '\uE008';

/** Input sources for a click on `element` with Shift held, tick by tick. */
function shiftClickActions(element) {
  const pause = { type: 'pause' };
  return [
    {
      type: 'key',
      id: 'keyboard',
      actions: [{ type: 'keyDown', value: SHIFT }, pause, pause, pause, { type: 'keyUp', value: SHIFT }],
    },
    {
      type: 'pointer',
      id: 'mouse',
      actions: [
        pause,
        { type: 'pointerMove', origin: { [ELEMENT_KEY]: element }, x: 0, y: 0 },
        { type: 'pointerDown', button: 0 },
        { type: 'pointerUp', button: 0 },
        pause,
      ],
    },
  ];
}

/** Input sources for a right-click on `element`. */
function rightClickActions(element) {
  return [
    {
      type: 'pointer',
      id: 'mouse',
      actions: [
        { type: 'pointerMove', origin: { [ELEMENT_KEY]: element }, x: 0, y: 0 },
        { type: 'pointerDown', button: 2 },
        { type: 'pointerUp', button: 2 },
      ],
    },
  ];
}

/** Start the app at `application` and return helpers bound to its session. */
export async function openApp(application) {
  const session = await wd('POST', '/session', {
    capabilities: { alwaysMatch: { 'tauri:options': { application } } },
  });
  const at = (path) => `/session/${session.sessionId}${path}`;
  return {
    request: (method, path, body) => wd(method, at(path), body),
    run: (script) => wd('POST', at('/execute/sync'), { script, args: [] }),
    find: async (using, value) => elementId(await wd('POST', at('/element'), { using, value })),
    click: (element) => wd('POST', at(`/element/${element}/click`), {}),
    shiftClick: (element) => wd('POST', at('/actions'), { actions: shiftClickActions(element) }),
    rightClick: (element) => wd('POST', at('/actions'), { actions: rightClickActions(element) }),
    type: (element, text) => wd('POST', at(`/element/${element}/value`), { text }),
    /** Run the next scripts inside the frame `element`; `topFrame` comes back out. */
    frame: (element) => wd('POST', at('/frame'), { id: { [ELEMENT_KEY]: element } }),
    topFrame: () => wd('POST', at('/frame'), { id: null }),
    url: () => wd('GET', at('/url')),
    windows: () => wd('GET', at('/window/handles')),
    screenshot: () => wd('GET', at('/screenshot')),
    async alertOpen() {
      try {
        await wd('GET', at('/alert/text'));
        return true;
      } catch {
        return false;
      }
    },
    close: () => wd('DELETE', at('')).catch(() => {}),
  };
}

/** Poll `check` until it returns something truthy. */
export async function waitUntil(what, check, timeoutMs = 10_000) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const value = await check();
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

export const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
