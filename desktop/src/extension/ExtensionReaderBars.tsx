import { extensionRegistry } from './registry';

/** Each extension's reader bar, once. With none it draws nothing at all. */
export function ExtensionReaderBars({ messageId }: { messageId: number | null }) {
  return extensionRegistry
    .readerBars()
    .map(({ extension, Component, host }) => <Component key={extension} host={host} messageId={messageId} />);
}
