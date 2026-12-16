// The screen recorded from the mock engine by the Rust test
// `export_screen_fixture_when_asked` (see desktop/src-tauri/app/src/bridge/tests.rs).
import type { ListWindow } from '../bindings/ListWindow';
import type { SearchSuggestionDto } from '../bindings/SearchSuggestionDto';
import type { Snapshot } from '../bindings/Snapshot';
import recorded from './fixtures/standard.json';

export interface ScreenFixture {
  snapshot: Snapshot;
  window: ListWindow;
  /** Prepared mail HTML by `doc_url`. */
  documents: Record<string, string>;
  /** The same list with three rows selected. */
  multi_select: { snapshot: Snapshot; window: ListWindow };
  /** Just after a delete, with Undo offered. */
  toast_undo: { snapshot: Snapshot; window: ListWindow };
  /** "Move to Folder" open over the second row. */
  move_picker: { snapshot: Snapshot; window: ListWindow };
  /** The third row's menu open. */
  row_menu: { snapshot: Snapshot; window: ListWindow };
  /** The first account's inbox menu open. */
  folder_menu: { snapshot: Snapshot; window: ListWindow };
  /** "New Folder" open. */
  folder_editor: { snapshot: Snapshot; window: ListWindow };
  /** The list header's menu open. */
  column_menu: { snapshot: Snapshot; window: ListWindow };
  /** Grouped into conversations, one of them open. */
  conversations: { snapshot: Snapshot; window: ListWindow };
  /** The results of a search, the first one open. */
  search: { snapshot: Snapshot; window: ListWindow };
  /** The main menu open. */
  main_menu: { snapshot: Snapshot; window: ListWindow };
  /** The command palette open. */
  palette: { snapshot: Snapshot; window: ListWindow };
  /** The activity log open after a delete. */
  activity: { snapshot: Snapshot; window: ListWindow };
  /** What the field offers for `invoice is:` during that search. */
  search_suggestions: SearchSuggestionDto[];
}

export const standardScreen = recorded as unknown as ScreenFixture;
