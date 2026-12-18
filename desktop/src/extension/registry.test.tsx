import { describe, expect, it, vi } from 'vitest';

import type { Intent } from '../bindings/Intent';
import { standardScreen } from '../test/screenFixture';
import { applyPatch, fromSnapshot } from '../state/screen';
import { extensionRegistry } from './registry';
import type { ExtensionHost } from './types';

const screen = fromSnapshot(standardScreen.snapshot);

function install(names: string[]) {
  const sent: Intent[] = [];
  const hosts = new Map<string, ExtensionHost>();
  const onPatch = new Map(names.map((name) => [name, vi.fn()]));
  extensionRegistry.install(
    names.map((name) => ({
      name,
      onPatch: onPatch.get(name),
      preferencesPages: { main: () => null },
    })),
    (intent) => sent.push(intent),
  );
  // The host a page would be given.
  for (const name of names) hosts.set(name, extensionRegistry.pageOf(name, 'main')!.host);
  return { sent, hosts, onPatch };
}

const patchFor = (extension: string, payload: unknown) =>
  applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'Extension', extension, payload } });

describe('web extensions', () => {
  it('extension_patch_reaches_only_its_subscribers', () => {
    const { hosts, onPatch } = install(['a', 'b']);
    const heardByA = vi.fn();
    const heardByB = vi.fn();
    const stop = hosts.get('a')!.subscribe(heardByA);
    hosts.get('b')!.subscribe(heardByB);

    const result = patchFor('a', { n: 1 });

    expect(result.kind).toBe('applied');
    expect(heardByA).toHaveBeenCalledExactlyOnceWith({ n: 1 });
    expect(onPatch.get('a')).toHaveBeenCalledExactlyOnceWith({ n: 1 });
    expect(heardByB).not.toHaveBeenCalled();
    expect(onPatch.get('b')).not.toHaveBeenCalled();

    stop();
    patchFor('a', { n: 2 });
    expect(heardByA).toHaveBeenCalledTimes(1);
  });

  it('drops a patch for an extension nobody registered', () => {
    const { onPatch } = install(['a']);
    expect(patchFor('ghost', 1).kind).toBe('applied');
    expect(onPatch.get('a')).not.toHaveBeenCalled();
  });

  it('host_send_wraps_the_payload_with_the_extension_name', () => {
    const { sent, hosts } = install(['a', 'b']);
    hosts.get('b')!.send({ type: 'ping' });
    hosts.get('a')!.openView('7');
    expect(sent).toEqual([
      { type: 'Extension', extension: 'b', payload: { type: 'ping' } },
      { type: 'SelectView', view: { kind: 'extension', id: '7' } },
    ]);
  });

  it('an_extension_page_opens_help_at_a_section_through_the_app', () => {
    const { sent, hosts } = install(['a']);
    hosts.get('a')!.openHelp!('echo-guide');
    hosts.get('a')!.openHelp!('rules');
    // The app decides whether the page has it; the host only passes it on.
    hosts.get('a')!.openHelp!('javascript:alert(1)');
    expect(sent).toEqual([
      { type: 'OpenHelpSection', section: 'echo-guide' },
      { type: 'OpenHelpSection', section: 'rules' },
      { type: 'OpenHelpSection', section: 'javascript:alert(1)' },
    ]);
  });

  it('a_document_patch_tells_the_frames_of_that_extension_only', () => {
    const { hosts } = install(['a', 'b']);
    const result = applyPatch(screen, {
      seq: screen.seq + 1,
      kind: { type: 'ExtensionDocument', extension: 'a', id: 'notes', url: 'alcedo-mail://localhost/ext/a/notes?k=ab' },
    });
    expect(result.kind).toBe('applied');
    expect(extensionRegistry.documentUrl(hosts.get('a')!, 'notes')).toBe('alcedo-mail://localhost/ext/a/notes?k=ab');
    expect(extensionRegistry.documentUrl(hosts.get('b')!, 'notes')).toBeNull();
  });

  it('a_refusal_reaches_only_that_extensions_refusal_listeners_and_not_its_patches', () => {
    const { hosts, onPatch } = install(['a', 'b']);
    const refusedA = vi.fn();
    const refusedB = vi.fn();
    const patchA = vi.fn();
    const stop = hosts.get('a')!.onRefused!(refusedA);
    hosts.get('b')!.onRefused!(refusedB);
    hosts.get('a')!.subscribe(patchA);

    const result = applyPatch(screen, {
      seq: screen.seq + 1,
      kind: { type: 'ExtensionRefused', extension: 'a', reason: 'too_large' },
    });

    expect(result.kind).toBe('applied');
    expect(refusedA).toHaveBeenCalledExactlyOnceWith('too_large');
    expect(refusedB).not.toHaveBeenCalled();
    expect(patchA).not.toHaveBeenCalled();
    expect(onPatch.get('a')).not.toHaveBeenCalled();
    stop();
    extensionRegistry.refused('a', 'unreadable');
    expect(refusedA).toHaveBeenCalledTimes(1);
    extensionRegistry.refused('ghost', 'unreadable');
  });

  it('keeps going when one listener throws', () => {
    const { hosts } = install(['a']);
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
    const later = vi.fn();
    hosts.get('a')!.subscribe(() => {
      throw new Error('boom');
    });
    hosts.get('a')!.subscribe(later);
    patchFor('a', 1);
    expect(later).toHaveBeenCalled();
    quiet.mockRestore();
  });
});
