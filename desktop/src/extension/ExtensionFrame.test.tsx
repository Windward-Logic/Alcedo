import { render } from '@testing-library/react';
import { act } from 'react';
import { describe, expect, it } from 'vitest';

import { ExtensionFrame } from './ExtensionFrame';
import { extensionRegistry } from './registry';
import type { ExtensionHost } from './types';

function install(names: string[]): Map<string, ExtensionHost> {
  extensionRegistry.install(
    names.map((name) => ({ name, preferencesPages: { main: () => null } })),
    () => {},
  );
  return new Map(names.map((name) => [name, extensionRegistry.pageOf(name, 'main')!.host]));
}

const frameOf = (container: HTMLElement) => container.querySelector('iframe');

describe('the extension frame', () => {
  it('the_extension_frame_has_no_script_or_same_origin_rights', () => {
    const hosts = install(['a']);
    extensionRegistry.setDocument('a', 'notes', 'alcedo-mail://localhost/ext/a/notes?k=ab');
    const { container } = render(<ExtensionFrame host={hosts.get('a')!} id="notes" title="Notes" />);

    const frame = frameOf(container)!;
    expect(frame.getAttribute('src')).toBe('alcedo-mail://localhost/ext/a/notes?k=ab');
    expect(frame.getAttribute('title')).toBe('Notes');
    // Exactly the mail frame's flags: links may ask for a new window, nothing else.
    expect(frame.getAttribute('sandbox')).toBe('allow-popups allow-popups-to-escape-sandbox');
    const rights = frame.getAttribute('sandbox')!.split(' ');
    for (const forbidden of ['allow-scripts', 'allow-same-origin', 'allow-forms', 'allow-top-navigation', 'allow-modals']) {
      expect(rights).not.toContain(forbidden);
    }
    expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
    expect(frame.getAttribute('srcdoc')).toBeNull();
  });

  it('shows_no_frame_until_rust_says_where_the_document_is_and_then_follows_it', () => {
    const hosts = install(['a']);
    const { container } = render(<ExtensionFrame host={hosts.get('a')!} id="notes" title="Notes" />);
    expect(frameOf(container)).toBeNull();

    act(() => extensionRegistry.setDocument('a', 'notes', 'alcedo-mail://localhost/ext/a/notes?k=one'));
    const first = frameOf(container);
    expect(first?.getAttribute('src')).toBe('alcedo-mail://localhost/ext/a/notes?k=one');

    // New bytes, a new address: a new frame.
    act(() => extensionRegistry.setDocument('a', 'notes', 'alcedo-mail://localhost/ext/a/notes?k=two'));
    expect(frameOf(container)?.getAttribute('src')).toBe('alcedo-mail://localhost/ext/a/notes?k=two');
    expect(container.contains(first)).toBe(false);
  });

  it('shows_only_the_document_of_its_own_extension', () => {
    const hosts = install(['a', 'b']);
    extensionRegistry.setDocument('b', 'notes', 'alcedo-mail://localhost/ext/b/notes?k=ab');
    const { container } = render(<ExtensionFrame host={hosts.get('a')!} id="notes" title="Notes" />);
    expect(frameOf(container)).toBeNull();
    // A host the registry did not make has no documents either.
    const stranger = { ...hosts.get('b')! };
    const other = render(<ExtensionFrame host={stranger} id="notes" title="Notes" />);
    expect(frameOf(other.container)).toBeNull();
    // And an extension nobody registered has its address dropped.
    extensionRegistry.setDocument('nobody', 'notes', 'alcedo-mail://localhost/ext/nobody/notes?k=ab');
    expect(extensionRegistry.documentUrl(hosts.get('a')!, 'notes')).toBeNull();
  });

  it('remembers_the_latest_sixteen_documents_of_an_extension', () => {
    const hosts = install(['a']);
    for (let n = 0; n < 20; n++) extensionRegistry.setDocument('a', `d${n}`, `alcedo-mail://localhost/ext/a/d${n}?k=ab`);
    const host = hosts.get('a')!;
    expect(extensionRegistry.documentUrl(host, 'd3')).toBeNull();
    expect(extensionRegistry.documentUrl(host, 'd4')).not.toBeNull();
    expect(extensionRegistry.documentUrl(host, 'd19')).not.toBeNull();
  });
});
