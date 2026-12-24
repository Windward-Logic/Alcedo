// The headless shell's own pointer, for WebKitGTK's native menus: the driver's
// clicks never open them. For the checks run by run-e2e.sh.
import { fakeDesktop, gv, pause, waitUntil } from './webdriver.mjs';

const BUTTONS = { left: 0x110, right: 0x111 };

/** Take the pointer of the maximized window of `app`; points are the page's. */
export async function takePointer(app) {
  // Where the pointer is, as the page sees it: the window does not know its
  // own place on a Wayland screen.
  await app.run(`window.addEventListener('mousemove', (e) => { window.__pointer = [e.clientX, e.clientY]; })`);
  const moveBy = async (dx, dy) => {
    await fakeDesktop('MovePointer', gv.i(Math.round(dx)), gv.i(Math.round(dy)));
    await pause(300);
  };
  // From the corner of the screen to somewhere over the window.
  await moveBy(-5000, -5000);
  await moveBy(300, 300);
  const [x, y] = await waitUntil('the pointer over the window', () => app.run('return window.__pointer;'));
  let at = { x, y };
  return {
    async moveTo(point) {
      await moveBy(point.x - at.x, point.y - at.y);
      at = point;
    },
    async click(button, times = 1) {
      for (let done = 0; done < times; done += 1) await fakeDesktop('Click', gv.i(BUTTONS[button]));
    },
    hold: (button) => fakeDesktop('HoldButton', gv.i(BUTTONS[button])),
    release: (button) => fakeDesktop('ReleaseButton', gv.i(BUTTONS[button])),
  };
}

/** The middle of the element at `xpath` in the open mail, as a point of the page. */
export async function pointInMail(app, xpath) {
  await app.run(`document.querySelector('iframe.mail-frame').scrollIntoView({ block: 'start' })`);
  const frameAt = await app.run(
    `const r = document.querySelector('iframe.mail-frame').getBoundingClientRect(); return { x: r.x, y: r.y };`,
  );
  await app.frame(await app.find('css selector', 'iframe.mail-frame'));
  const box = await app.request('GET', `/element/${await app.find('xpath', xpath)}/rect`);
  await app.topFrame();
  return { x: frameAt.x + box.x + box.width / 2, y: frameAt.y + box.y + box.height / 2 };
}
