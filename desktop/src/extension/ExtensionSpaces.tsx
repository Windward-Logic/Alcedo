import { useEffect, useRef } from 'react';

import type { SpaceDto } from '../bindings/SpaceDto';
import type { SpacesDto } from '../bindings/SpacesDto';
import { PlainTitleBar } from '../components/TitleBar';
import { extensionRegistry } from './registry';

/** The space on screen, in place of the mail: the component its extension
 * registered for it, mounted while Rust says it is shown and unmounted when it
 * is left. Another space mounts afresh. Draws nothing while the mail or
 * Contacts is on screen. */
export function ExtensionSpaces({ spaces }: { spaces: SpacesDto }) {
  const shown = spaces.shown === null ? undefined : spaces.spaces.find((space) => space.action === spaces.shown);
  if (!shown) return null;
  return <ShownSpace key={shown.action} space={shown} />;
}

function ShownSpace({ space }: { space: SpaceDto }) {
  const area = useRef<HTMLElement>(null);
  // The keyboard moves into the space, unless its component already took it.
  useEffect(() => {
    const element = area.current;
    if (element && !element.contains(document.activeElement)) element.focus();
  }, []);
  const found = extensionRegistry.spaceOf(space.extension, space.space);
  if (!found) console.debug('no web component for the space', space.extension, space.space);
  return (
    <main
      ref={area}
      className="content extension-space"
      aria-label={space.title}
      tabIndex={-1}
      data-extension={space.extension}
      data-space={space.space}
    >
      <PlainTitleBar title={space.title} />
      {found && <found.Component host={found.host} />}
    </main>
  );
}
