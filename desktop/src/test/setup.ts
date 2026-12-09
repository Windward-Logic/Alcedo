import '@testing-library/jest-dom/vitest';

// jsdom has no layout. Give elements a size so the virtual list renders the
// rows that would fit, and stub the observers and media queries it lacks.
const VIEWPORT = { width: 1000, height: 640 };

class ResizeObserverStub {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver ??= ResizeObserverStub as unknown as typeof ResizeObserver;

for (const [name, value] of [
  ['offsetHeight', VIEWPORT.height],
  ['clientHeight', VIEWPORT.height],
  ['offsetWidth', VIEWPORT.width],
  ['clientWidth', VIEWPORT.width],
] as const) {
  Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get: () => value });
}
HTMLElement.prototype.getBoundingClientRect = function () {
  return { x: 0, y: 0, top: 0, left: 0, bottom: VIEWPORT.height, right: VIEWPORT.width, ...VIEWPORT, toJSON: () => ({}) };
};
HTMLElement.prototype.scrollTo = function () {};

window.matchMedia ??= ((query: string) => ({
  matches: false,
  media: query,
  onchange: null,
  addEventListener: () => {},
  removeEventListener: () => {},
  addListener: () => {},
  removeListener: () => {},
  dispatchEvent: () => false,
})) as typeof window.matchMedia;
