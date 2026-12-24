// The screen as the front end holds it: the last snapshot with every patch
// since applied. Pure functions, so the rules are tested without React.
import type { AboutDialogDto } from '../bindings/AboutDialogDto';
import type { AccountPickerDto } from '../bindings/AccountPickerDto';
import type { AccountDto } from '../bindings/AccountDto';
import type { ActionDto } from '../bindings/ActionDto';
import type { ActivityDto } from '../bindings/ActivityDto';
import type { AddAccountDto } from '../bindings/AddAccountDto';
import type { AppearanceDto } from '../bindings/AppearanceDto';
import type { AuthBannerDto } from '../bindings/AuthBannerDto';
import type { AuthNoticeDto } from '../bindings/AuthNoticeDto';
import type { ComposerDto } from '../bindings/ComposerDto';
import type { ConfirmDto } from '../bindings/ConfirmDto';
import type { ContactsDto } from '../bindings/ContactsDto';
import type { ExtensionRefusalReason } from '../bindings/ExtensionRefusalReason';
import type { ExtensionRowDto } from '../bindings/ExtensionRowDto';
import type { FolderEditorDto } from '../bindings/FolderEditorDto';
import type { FolderPaneDto } from '../bindings/FolderPaneDto';
import type { FolderPickerDto } from '../bindings/FolderPickerDto';
import type { FolderTreeDto } from '../bindings/FolderTreeDto';
import type { ListMeta } from '../bindings/ListMeta';
import type { MessageWindowDto } from '../bindings/MessageWindowDto';
import type { MenuDto } from '../bindings/MenuDto';
import type { PaletteDto } from '../bindings/PaletteDto';
import type { Patch } from '../bindings/Patch';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import type { ReaderDto } from '../bindings/ReaderDto';
import type { RulesDto } from '../bindings/RulesDto';
import type { SettingsDto } from '../bindings/SettingsDto';
import type { ShortcutsDialogDto } from '../bindings/ShortcutsDialogDto';
import type { SignInDto } from '../bindings/SignInDto';
import type { SourceViewerDto } from '../bindings/SourceViewerDto';
import type { SpacesDto } from '../bindings/SpacesDto';
import type { Snapshot } from '../bindings/Snapshot';
import type { StatusDto } from '../bindings/StatusDto';
import type { ToastDto } from '../bindings/ToastDto';
import type { UnreadDto } from '../bindings/UnreadDto';
import type { ViewKey } from '../bindings/ViewKey';
import { extensionRegistry } from '../extension/registry';

export interface Screen {
  /** Number of the last patch applied. */
  seq: number;
  accounts: AccountDto[];
  folderTrees: FolderTreeDto[];
  /** The extensions' lists in the sidebar. */
  extensionRows: ExtensionRowDto[];
  unread: UnreadDto[];
  view: ViewKey;
  list: ListMeta;
  reader: ReaderDto | null;
  status: StatusDto;
  authRequired: AuthNoticeDto[];
  authBanner: AuthBannerDto | null;
  settings: SettingsDto;
  /** The look every window applies (theme, accent, text size). */
  appearance: AppearanceDto;
  /** The key bindings and their actions; fixed for the run. */
  actions: ActionDto[];
  toasts: ToastDto[];
  /** The question that waits for an answer, if any. */
  confirm: ConfirmDto | null;
  /** The message being written in the main window, if there is one. */
  composer: ComposerDto | null;
  /** The messages written in windows of their own. */
  windows: ComposerDto[];
  /** The folder picker, while it is open. */
  picker: FolderPickerDto | null;
  /** The main menu or a right-click menu, while one is open. */
  menu: MenuDto | null;
  /** The command palette, while it is open. */
  palette: PaletteDto | null;
  /** The activity log, while it is open. */
  activity: ActivityDto | null;
  /** The New Folder or Edit Folder dialog, while it is open. */
  folderEditor: FolderEditorDto | null;
  /** The browser sign-ins, one per place (banner, add-account dialog,
   * account page), while one runs or until how it ended is put away. */
  signIns: SignInDto[];
  /** The add-account dialog, while it is open. */
  addAccount: AddAccountDto | null;
  /** The Preferences window, while it is open. */
  preferences: PreferencesDto | null;
  /** The address book's pane and dialogs. */
  contacts: ContactsDto;
  /** The Rules dialog and the rule editor. */
  rules: RulesDto;
  /** The keyboard shortcuts dialog, while it is open. */
  shortcuts: ShortcutsDialogDto | null;
  /** The About dialog, while it is open. */
  about: AboutDialogDto | null;
  /** The folder pane's account switcher; null when the pane stacks its accounts. */
  accountPicker: AccountPickerDto | null;
  /** The stacked layout's headings, the hidden accounts and the divider's limits. */
  folderPane: FolderPaneDto;
  /** The messages open in windows of their own, by message id. */
  messageWindows: MessageWindowDto[];
  /** The "Message Source" dialog over the main window, while it is open. */
  sourceViewer: SourceViewerDto | null;
  /** The extensions' spaces on the rail and the one on screen. */
  spaces: SpacesDto;
  /** Grows each time Rust asks for the keyboard in the search field. */
  searchFocus: number;
  /** Whether the last such request selects what is in the field. */
  searchSelectAll: boolean;
}

export type PatchResult =
  | { kind: 'applied'; screen: Screen }
  /** Already part of the screen (sent before the snapshot was taken). */
  | { kind: 'stale' }
  /** One or more patches went missing: fetch a new snapshot. */
  | { kind: 'gap' };

const NO_SPACES: SpacesDto = { spaces: [], shown: null };

export function fromSnapshot(snapshot: Snapshot): Screen {
  return {
    seq: snapshot.seq,
    accounts: snapshot.accounts,
    folderTrees: snapshot.folder_trees,
    // A recording from before extensions existed has none.
    extensionRows: snapshot.extension_rows ?? [],
    unread: snapshot.unread,
    view: snapshot.view,
    list: snapshot.list,
    reader: snapshot.reader,
    status: snapshot.status,
    authRequired: snapshot.auth_required,
    authBanner: snapshot.auth_banner,
    settings: snapshot.settings,
    appearance: snapshot.appearance,
    actions: snapshot.actions,
    toasts: snapshot.toasts,
    confirm: snapshot.confirm,
    composer: snapshot.composer,
    windows: snapshot.windows,
    picker: snapshot.picker,
    menu: snapshot.menu,
    palette: snapshot.palette,
    activity: snapshot.activity,
    folderEditor: snapshot.folder_editor,
    signIns: snapshot.sign_ins,
    addAccount: snapshot.add_account,
    preferences: snapshot.preferences,
    contacts: snapshot.contacts,
    rules: snapshot.rules,
    shortcuts: snapshot.shortcuts,
    about: snapshot.about,
    // A recording from before the slot existed has none.
    accountPicker: snapshot.account_picker ?? null,
    folderPane: snapshot.folder_pane,
    // A recording from before the slots existed has neither.
    messageWindows: snapshot.message_windows ?? [],
    sourceViewer: snapshot.source_viewer ?? null,
    // A recording from before spaces existed has none.
    spaces: snapshot.spaces ?? NO_SPACES,
    searchFocus: 0,
    searchSelectAll: true,
  };
}

/** `onExtension` receives the payload of an extension's patch; the page's
 * registry by default, which hands it to that extension only. `onDocument`
 * receives where one of its documents is served now, and `onRefused` why the
 * app refused one of its page's requests. */
// eslint-disable-next-line max-lines-per-function
export function applyPatch(
  screen: Screen,
  patch: Patch,
  onExtension: (extension: string, payload: unknown) => void = (extension, payload) => extensionRegistry.dispatch(extension, payload),
  onDocument: (extension: string, id: string, url: string) => void = (extension, id, url) =>
    extensionRegistry.setDocument(extension, id, url),
  onRefused: (extension: string, reason: ExtensionRefusalReason) => void = (extension, reason) =>
    extensionRegistry.refused(extension, reason),
): PatchResult {
  if (patch.seq <= screen.seq) return { kind: 'stale' };
  if (patch.seq !== screen.seq + 1) return { kind: 'gap' };
  const next: Screen = { ...screen, seq: patch.seq };
  const kind = patch.kind;
  switch (kind.type) {
    case 'Accounts':
      next.accounts = kind.accounts;
      break;
    case 'FolderTree':
      next.folderTrees = upsertTree(screen.folderTrees, kind.tree, screen.accounts);
      break;
    case 'FolderTreeRemoved':
      next.folderTrees = screen.folderTrees.filter((tree) => tree.account !== kind.account);
      break;
    case 'Unread':
      next.unread = kind.unread;
      break;
    case 'ListChanged':
      next.list = kind.list;
      next.view = kind.list.view;
      break;
    case 'Reader':
      next.reader = kind.reader;
      break;
    case 'Status':
      next.status = kind.status;
      break;
    case 'AuthRequired':
      next.authRequired = kind.notices;
      break;
    case 'AuthBanner':
      next.authBanner = kind.banner;
      break;
    case 'FocusSearch':
      next.searchFocus = screen.searchFocus + 1;
      next.searchSelectAll = kind.select_all;
      break;
    case 'Settings':
      next.settings = kind.settings;
      break;
    case 'Appearance':
      next.appearance = kind.appearance;
      break;
    case 'Palette':
      next.palette = kind.palette;
      break;
    case 'Toasts':
      next.toasts = kind.toasts;
      break;
    case 'Confirm':
      next.confirm = kind.confirm;
      break;
    case 'Composer':
      next.composer = kind.composer;
      break;
    case 'ComposerWindow':
      next.windows = upsertWindow(screen.windows, kind.id, kind.composer);
      break;
    case 'Picker':
      next.picker = kind.picker;
      break;
    case 'Menu':
      next.menu = kind.menu;
      break;
    case 'Activity':
      next.activity = kind.activity;
      break;
    case 'FolderEditor':
      next.folderEditor = kind.editor;
      break;
    case 'SignInProgress':
      next.signIns = kind.sign_ins;
      break;
    case 'AddAccount':
      next.addAccount = kind.dialog;
      break;
    case 'Preferences':
      next.preferences = kind.preferences;
      break;
    case 'Contacts':
      next.contacts = kind.contacts;
      break;
    case 'Rules':
      next.rules = kind.rules;
      break;
    case 'Actions':
      next.actions = kind.actions;
      break;
    case 'Shortcuts':
      next.shortcuts = kind.dialog;
      break;
    case 'About':
      next.about = kind.dialog;
      break;
    case 'AccountPicker':
      next.accountPicker = kind.picker;
      break;
    case 'FolderPane':
      next.folderPane = kind.pane;
      break;
    case 'MessageWindow':
      next.messageWindows = upsertMessageWindow(screen.messageWindows, kind.id, kind.window);
      break;
    case 'SourceViewer':
      next.sourceViewer = kind.viewer;
      break;
    case 'ExtensionRows':
      next.extensionRows = kind.rows;
      break;
    case 'Spaces':
      next.spaces = kind.spaces;
      break;
    case 'Extension':
      // Nothing on the screen changes; the extension's own page reacts.
      onExtension(kind.extension, kind.payload);
      break;
    case 'ExtensionDocument':
      // Likewise: only that extension's frames look at the address.
      onDocument(kind.extension, kind.id, kind.url);
      break;
    case 'ExtensionRefused':
      // Likewise: only that extension's pages hear it.
      onRefused(kind.extension, kind.reason);
      break;
  }
  return { kind: 'applied', screen: next };
}

/** Replace the message `id` in its window, add it, or (`null`) take it out. */
function upsertWindow(windows: ComposerDto[], id: number, composer: ComposerDto | null): ComposerDto[] {
  const others = windows.filter((open) => open.id !== id);
  return composer ? [...others, composer].sort((a, b) => a.id - b.id) : others;
}

/** Replace the message window `id`, add it, or (`null`) take it out. */
function upsertMessageWindow(windows: MessageWindowDto[], id: number, window: MessageWindowDto | null): MessageWindowDto[] {
  const others = windows.filter((open) => open.id !== id);
  return window ? [...others, window].sort((a, b) => a.id - b.id) : others;
}

/** Replace the account's tree, or add it in account order. */
function upsertTree(
  trees: FolderTreeDto[],
  tree: FolderTreeDto,
  accounts: AccountDto[],
): FolderTreeDto[] {
  const others = trees.filter((existing) => existing.account !== tree.account);
  const order = new Map(accounts.map((account, index) => [account.id, index]));
  const position = (t: FolderTreeDto) => order.get(t.account) ?? Number.MAX_SAFE_INTEGER;
  return [...others, tree].sort((a, b) => position(a) - position(b));
}

export function sameView(a: ViewKey, b: ViewKey): boolean {
  return viewId(a) === viewId(b);
}

export function viewId(view: ViewKey): string {
  return view.kind === 'folder' || view.kind === 'extension' ? `${view.kind}:${view.id}` : view.kind;
}
