import { describe, expect, it, vi } from 'vitest';

import type { Patch } from '../bindings/Patch';
import { fakeIpc } from '../test/fakeIpc';
import { standardScreen } from '../test/screenFixture';
import type { Screen } from './screen';
import { ScreenSync } from './sync';

const base = standardScreen.snapshot;

function errorPatch(seq: number, message = `error ${seq}`): Patch {
  return { seq, kind: { type: 'Error', message } };
}

async function started() {
  const fake = fakeIpc();
  const published: Screen[] = [];
  const sync = new ScreenSync(fake.ipc, (screen) => published.push(screen));
  await sync.start();
  return { ...fake, published, latest: () => published[published.length - 1]! };
}

describe('ScreenSync', () => {
  it('applies patches that follow the snapshot in order', async () => {
    const { emit, latest } = await started();
    emit(errorPatch(base.seq + 1, 'first'));
    emit(errorPatch(base.seq + 2, 'second'));
    expect(latest().seq).toBe(base.seq + 2);
    expect(latest().error).toBe('second');
  });

  it('ignores patches the snapshot already contains', async () => {
    const { emit, latest, published } = await started();
    const count = published.length;
    emit(errorPatch(base.seq));
    expect(published.length).toBe(count);
    expect(latest().error).toBeNull();
  });

  it('fetches a new snapshot when a patch number is skipped', async () => {
    const { ipc, emit } = await started();
    expect(ipc.appReady).toHaveBeenCalledTimes(1);
    emit(errorPatch(base.seq + 2));
    await vi.waitFor(() => expect(ipc.appReady).toHaveBeenCalledTimes(2));
  });

  it('applies patches that arrive while the snapshot loads', async () => {
    const fake = fakeIpc();
    let release: () => void = () => {};
    fake.ipc.appReady.mockImplementationOnce(
      () => new Promise((resolve) => (release = () => resolve(base))),
    );
    const published: Screen[] = [];
    const sync = new ScreenSync(fake.ipc, (screen) => published.push(screen));
    const starting = sync.start();
    await vi.waitFor(() => expect(fake.ipc.appReady).toHaveBeenCalled());
    fake.emit(errorPatch(base.seq + 1, 'during load'));
    release();
    await starting;
    expect(published[published.length - 1]!.error).toBe('during load');
  });

  it('stops applying patches once stopped', async () => {
    const fake = fakeIpc();
    const published: Screen[] = [];
    const sync = new ScreenSync(fake.ipc, (screen) => published.push(screen));
    await sync.start();
    const count = published.length;
    sync.stop();
    fake.emit(errorPatch(base.seq + 1));
    expect(published.length).toBe(count);
  });
});

describe('ScreenSync after a resync', () => {
  it('drops a patch that still does not fit instead of resyncing forever', async () => {
    const { ipc, emit, latest } = await started();
    emit(errorPatch(base.seq + 5));
    // The gap, then one retry; a snapshot that never catches up stops there.
    await vi.waitFor(() => expect(ipc.appReady).toHaveBeenCalledTimes(3));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(ipc.appReady).toHaveBeenCalledTimes(3);
    expect(latest().error).toBeNull();
  });

  it('fetches one more snapshot when a patch was lost while the snapshot loaded', async () => {
    const fake = fakeIpc();
    let release: () => void = () => {};
    fake.ipc.appReady.mockImplementationOnce(
      () => new Promise((resolve) => (release = () => resolve(base))),
    );
    const caughtUp = { ...base, seq: base.seq + 2 };
    fake.ipc.appReady.mockImplementationOnce(async () => caughtUp);
    const published: Screen[] = [];
    const sync = new ScreenSync(fake.ipc, (screen) => published.push(screen));
    const starting = sync.start();
    await vi.waitFor(() => expect(fake.ipc.appReady).toHaveBeenCalled());
    // Patch base+1 never arrives; base+2 does, while the first snapshot loads.
    fake.emit(errorPatch(base.seq + 2, 'after the lost one'));
    release();
    await starting;
    // No live patch follows (an idle account): the screen must still catch up.
    await vi.waitFor(() => expect(published[published.length - 1]!.seq).toBe(base.seq + 2));
    expect(fake.ipc.appReady).toHaveBeenCalledTimes(2);
  });
});
