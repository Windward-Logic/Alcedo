import type { ExtensionGroupDto } from '../bindings/ExtensionGroupDto';
import { extensionRegistry } from './registry';

/** The groups Rust lists for the shown tab, in its order. A group its web side
 * did not register draws nothing. */
export function ExtensionGroups({ groups }: { groups: ExtensionGroupDto[] }) {
  return groups.map(({ id, extension, group }) => {
    const found = extensionRegistry.groupOf(extension, group);
    if (!found) return null;
    const { Component, host } = found;
    return <Component key={id} host={host} />;
  });
}
