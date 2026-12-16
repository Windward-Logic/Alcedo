import { extensionRegistry } from './registry';

/** Each extension's overlay, once. With none it draws nothing at all. */
export function ExtensionOverlays() {
  return extensionRegistry
    .overlays()
    .map(({ extension, Component, host }) => <Component key={extension} host={host} />);
}
