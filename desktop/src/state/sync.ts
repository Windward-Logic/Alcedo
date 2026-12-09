// Keeps the front end's screen in step with Rust: one snapshot, then every
// numbered patch. A missing number means a patch was lost (or the page was
// reloaded mid-stream), so it fetches a fresh snapshot.
import type { Patch } from '../bindings/Patch';
import type { Ipc } from '../ipc/types';
import { applyPatch, fromSnapshot, type Screen } from './screen';

export class ScreenSync {
  private screen: Screen | null = null;
  /** Patches that arrived while a snapshot was loading. */
  private queue: Patch[] = [];
  private loading = false;
  private stopped = false;
  private unlisten: (() => void) | null = null;

  constructor(
    private readonly ipc: Ipc,
    private readonly publish: (screen: Screen) => void,
  ) {}

  /** Listen first, then fetch the snapshot, so no patch slips between. */
  async start(): Promise<void> {
    const unlisten = await this.ipc.onPatch((patch) => this.receive(patch));
    if (this.stopped) {
      unlisten();
      return;
    }
    this.unlisten = unlisten;
    await this.resync();
  }

  stop(): void {
    this.stopped = true;
    this.unlisten?.();
    this.unlisten = null;
  }

  private receive(patch: Patch): void {
    if (this.loading || !this.screen) {
      this.queue.push(patch);
      // No screen and nothing loading: the last snapshot failed; try again.
      if (!this.loading) void this.resync();
      return;
    }
    this.apply([patch], 'resync');
  }

  /** Apply `patches` in order. On a gap, live patches keep the rest and
   * resync; patches replayed after a snapshot are dropped instead (the next
   * live patch shows whether anything is still missing), so a patch that
   * never fits cannot fetch snapshots forever. */
  private apply(patches: Patch[], onGap: 'resync' | 'drop'): void {
    for (const [index, patch] of patches.entries()) {
      if (!this.screen) return;
      const result = applyPatch(this.screen, patch);
      if (result.kind === 'gap') {
        if (onGap === 'drop') continue;
        this.queue.push(...patches.slice(index));
        void this.resync();
        return;
      }
      if (result.kind === 'applied') {
        this.screen = result.screen;
        this.publish(result.screen);
      }
    }
  }

  async resync(): Promise<void> {
    if (this.loading || this.stopped) return;
    this.loading = true;
    try {
      const snapshot = await this.ipc.appReady();
      if (this.stopped) return;
      this.screen = fromSnapshot(snapshot);
      this.publish(this.screen);
    } catch (error: unknown) {
      console.error('could not load the screen', error);
      return;
    } finally {
      this.loading = false;
    }
    const queued = this.queue.splice(0).sort((a, b) => a.seq - b.seq);
    this.apply(queued, 'drop');
  }
}
