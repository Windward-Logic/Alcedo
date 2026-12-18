import type { ComponentType } from 'react';

import type { ExtensionFocusDto } from '../bindings/ExtensionFocusDto';
import { extensionRegistry } from './registry';
import type { PreferencesPageProps } from './types';

/** The Preferences page the extension registered for a tab, or nothing when
 * it registered none (the tab is Rust's list; the page is the web side's).
 * `focus` is what the extension's rules opened the page with. */
export function ExtensionPage({ extension, page, focus }: { extension: string; page: string; focus: ExtensionFocusDto | null }) {
  const found = extensionRegistry.pageOf(extension, page);
  if (!found) return null;
  // The `preferencesPages` slot holds components of these props.
  const Component = found.Component as ComponentType<PreferencesPageProps>;
  return (
    <div className="prefs-page extension-page" data-extension={extension}>
      <Component host={found.host} focus={focus} />
    </div>
  );
}
