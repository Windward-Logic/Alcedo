// The screen recorded from the mock engine by the Rust test
// `export_screen_fixture_when_asked` (see desktop/src-tauri/src/bridge/tests.rs).
import type { ListWindow } from '../bindings/ListWindow';
import type { Snapshot } from '../bindings/Snapshot';
import recorded from './fixtures/standard.json';

export interface ScreenFixture {
  snapshot: Snapshot;
  window: ListWindow;
  /** Prepared mail HTML by `doc_url`. */
  documents: Record<string, string>;
}

export const standardScreen = recorded as unknown as ScreenFixture;
