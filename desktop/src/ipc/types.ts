import type { Intent } from '../bindings/Intent';
import type { ListWindow } from '../bindings/ListWindow';
import type { Patch } from '../bindings/Patch';
import type { Snapshot } from '../bindings/Snapshot';
import type { ViewKey } from '../bindings/ViewKey';

/** Everything the front end asks of the Rust side. Components receive it
 * through context, so tests and the screenshot run swap in a fake. */
export interface Ipc {
  appReady(): Promise<Snapshot>;
  intent(intent: Intent): Promise<void>;
  listWindow(view: ViewKey, start: number, len: number): Promise<ListWindow>;
  /** Calls `onPatch` for every patch; resolves to a function that stops it. */
  onPatch(onPatch: (patch: Patch) => void): Promise<() => void>;
}
