import { extensionRegistry } from './registry';

/** The Preferences page the extension registered for a tab, or nothing when
 * it registered none (the tab is Rust's list; the page is the web side's). */
export function ExtensionPage({ extension, page }: { extension: string; page: string }) {
  const found = extensionRegistry.pageOf(extension, page);
  if (!found) return null;
  const { Component, host } = found;
  return (
    <div className="prefs-page extension-page" data-extension={extension}>
      <Component host={host} />
    </div>
  );
}
