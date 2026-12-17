import type { KeyboardEvent, SyntheticEvent } from 'react';

import { extensionRegistry } from './registry';

/** Key presses that happened in an extension's composer tool, also inside a
 * dialog it shows through a portal (React bubbles those along its own tree). */
const fromTools = new WeakSet<Event>();

/** Whether `event` happened in an extension's composer tool: the composer's
 * own keys (Escape discards, Ctrl+Enter sends) must not act on it. */
export function isFromComposerTools(event: SyntheticEvent): boolean {
  return fromTools.has(event.nativeEvent);
}

const markAsFromTools = (event: KeyboardEvent) => {
  fromTools.add(event.nativeEvent);
};

/** Each extension's composer tool component, once, for the composer
 * `composerId`. With none it draws nothing at all. */
export function ExtensionComposerTools({ composerId }: { composerId: number }) {
  const tools = extensionRegistry.composerTools();
  if (tools.length === 0) return null;
  return (
    <div className="composer-extension-tools" onKeyDown={markAsFromTools}>
      {tools.map(({ extension, Component, host }) => (
        <Component key={extension} host={host} composerId={composerId} />
      ))}
    </div>
  );
}
