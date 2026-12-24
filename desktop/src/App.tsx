import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import type { ActionDto } from './bindings/ActionDto';
import type { Intent } from './bindings/Intent';
import { AboutDialog } from './components/AboutDialog';
import { ActivityDialog } from './components/ActivityDialog';
import { AddAccountDialog } from './components/AddAccountDialog';
import { AppRail } from './components/AppRail';
import { AuthBanner } from './components/AuthBanner';
import { CommandPalette } from './components/CommandPalette';
import { Composer } from './components/Composer';
import { ConfirmDialog } from './components/ConfirmDialog';
import { ContactsPane, contactsKeyScope } from './components/ContactsPane';
import { AddSenderDialog } from './components/SenderPopover';
import { ContextMenu, type Point } from './components/ContextMenu';
import { FolderEditorDialog } from './components/FolderEditorDialog';
import { FolderPane } from './components/FolderPane';
import { FolderPickerDialog } from './components/FolderPickerDialog';
import { ListHeaderStart, MailToolbar, MainMenuButton, ViewOptionsButton } from './components/HeaderButtons';
import { MessageList } from './components/MessageList';
import { PreferencesDialog } from './components/PreferencesDialog';
import { Reader } from './components/Reader';
import { ReaderActions } from './components/ReaderActions';
import { RulesDialog, rulesKeyScope } from './components/RulesDialog';
import { SearchBar } from './components/SearchBar';
import { ShortcutsDialog } from './components/ShortcutsDialog';
import { SourceViewerDialog } from './components/SourceViewerDialog';
import { StatusBar } from './components/StatusBar';
import { PlainTitleBar } from './components/TitleBar';
import { Toasts } from './components/Toasts';
import { ExtensionOverlays } from './extension/ExtensionOverlays';
import { ExtensionReaderBars } from './extension/ExtensionReaderBars';
import { ExtensionSpaces } from './extension/ExtensionSpaces';
import { t } from './i18n/t';
import { sendIntent, useIpc } from './ipc/context';
import { useRefuseStrayDrops } from './state/dragMessages';
import type { Screen } from './state/screen';
import { useShortcuts } from './state/shortcuts';
import { useScreen } from './state/useScreen';
import { ThemeContext, useAppearance, watchSystemTheme } from './theme';

export function App() {
  const ipc = useIpc();
  const screen = useScreen(ipc);
  useEffect(() => watchSystemTheme((dark) => sendIntent(ipc, { type: 'SetTheme', system_dark: dark })), [ipc]);
  useAppearance(screen?.appearance);
  const send = useCallback((intent: Intent) => sendIntent(ipc, intent), [ipc]);
  if (!screen) {
    return (
      <div className="window">
        <PlainTitleBar />
        <div className="starting">{t('Loading…')}</div>
      </div>
    );
  }
  return (
    <ThemeContext.Provider value={screen.appearance.theme}>
      <MainWindow screen={screen} send={send} />
    </ThemeContext.Provider>
  );
}

const NO_ACTIONS: ActionDto[] = [];

const HIDDEN = { display: 'none' } as const;
const CONTENTS = { display: 'contents' } as const;

/** What opens the menu beside each mail button that has one (GNOME's split
 * buttons). */
const BUTTON_MENUS: Partial<Record<string, Intent>> = {
  'win.mail-reply': { type: 'OpenReplyMenu' },
  'win.mail-forward': { type: 'OpenForwardMenu' },
};

type Covering = Pick<
  Screen,
  | 'actions'
  | 'confirm'
  | 'picker'
  | 'folderEditor'
  | 'activity'
  | 'addAccount'
  | 'preferences'
  | 'menu'
  | 'palette'
  | 'contacts'
  | 'rules'
  | 'shortcuts'
  | 'about'
  | 'spaces'
>;

/** The keys in effect. A question or a dialog takes them all; behind a menu,
 * the palette, the Contacts pane or an extension's space only those that work
 * anywhere stay (Compose among them), and the ones that close the palette
 * again. Each area says how much it takes. */
function keysInEffect({
  actions,
  confirm,
  picker,
  folderEditor,
  activity,
  addAccount,
  preferences,
  menu,
  palette,
  contacts,
  rules,
  shortcuts,
  about,
  spaces,
}: Covering): ActionDto[] {
  if (confirm ?? picker ?? folderEditor ?? activity ?? addAccount ?? preferences ?? shortcuts ?? about) return NO_ACTIONS;
  const areas = [contactsKeyScope(contacts), rulesKeyScope(rules), spaces.shown === null ? 'none' : 'app'];
  if (areas.includes('all')) return NO_ACTIONS;
  if (!menu && !palette && !areas.includes('app')) return actions;
  return actions.filter((action) => action.scope === 'app' || action.id === palette?.toggle_action);
}

// eslint-disable-next-line max-lines-per-function
function MainWindow({ screen, send }: { screen: Screen; send(intent: Intent): void }) {
  const ipc = useIpc();
  const submit = useCallback((intent: Intent) => ipc.intent(intent), [ipc]);
  const { settings, composer } = screen;
  const composeButton = screen.list.header.mail.find((button) => button.action === 'app.compose');
  // A folder of another account, Compose over an open message, or a palette
  // entry that goes to a folder rewrite the message being written, so the
  // body as typed goes first, in the composer's own order.
  const sendAfterBodyRef = useRef<((intent: Intent) => void) | null>(null);
  const sendAfterBody = useCallback(
    (intent: Intent) => (sendAfterBodyRef.current ? sendAfterBodyRef.current(intent) : send(intent)),
    [send],
  );
  const runAction = useCallback((id: string) => sendAfterBody({ type: 'RunAction', id }), [sendAfterBody]);
  const { actions, confirm, picker, folderEditor, activity, addAccount, preferences, menu, palette } = screen;
  const { contacts, rules, shortcuts, about, spaces } = screen;
  const keys = useMemo(
    () =>
      keysInEffect({
        actions,
        confirm,
        picker,
        folderEditor,
        activity,
        addAccount,
        preferences,
        menu,
        palette,
        contacts,
        rules,
        shortcuts,
        about,
        spaces,
      }),
    [actions, confirm, picker, folderEditor, activity, addAccount, preferences, menu, palette, contacts, rules, shortcuts, about, spaces],
  );
  useShortcuts(keys, runAction);
  useRefuseStrayDrops();
  const [menuAt, setMenuAt] = useState<Point>({ x: 0, y: 0 });
  // Contacts or an extension's space takes the mail's place.
  const mailCovered = contacts.pane !== null || spaces.shown !== null;
  const { header } = screen.list;
  // At the head of the folder pane, or of the list while that is hidden: it
  // must stay in reach, and the menu opens under the one there is.
  const menuButton = header.main_menu.map((button) => (
    <MainMenuButton key={button.action} button={button} onRun={runAction} />
  ));
  const openMenuAt = (at: Point, opens: Intent) => {
    setMenuAt(at);
    send(opens);
  };
  return (
    <div className="window">
      <div className="window-body">
        {settings.rail_visible && (
          <AppRail
            canCompose={composeButton?.enabled ?? false}
            composeTooltip={composeButton?.tooltip}
            contactsOpen={contacts.pane !== null}
            spaces={spaces.spaces}
            shownSpace={spaces.shown}
            onRun={runAction}
          />
        )}
        {/* GNOME's Contacts pane, and a space, cover the folders too. */}
        <div style={mailCovered ? HIDDEN : CONTENTS}>
          {settings.folders_docked && (
            <FolderPane
              accounts={screen.accounts}
              needsSignIn={screen.authRequired.map((notice) => notice.account)}
              trees={screen.folderTrees}
              picker={screen.accountPicker}
              unread={screen.unread}
              pane={screen.folderPane}
              extensionRows={screen.extensionRows}
              view={screen.view}
              width={settings.folder_pane_width}
              menuButton={menuButton}
              send={send}
              onSelect={(view) => sendAfterBody({ type: 'SelectView', view })}
              onToggleFolder={(account, path) => send({ type: 'ToggleFolder', account, path })}
              onToggleAccount={(account) => send({ type: 'ToggleAccount', account })}
              onChooseAccount={(account) => sendAfterBody({ type: 'ChooseAccount', account })}
              onAddAccount={() => runAction('app.add-account')}
              onDropMessage={(folder, id, copy) => send({ type: 'DropOnFolder', folder, id, copy })}
              onOpenMenu={(target, at) => {
                setMenuAt(at);
                send({ type: 'OpenFolderMenu', target });
              }}
            />
          )}
        </div>
        {/* The Contacts pane, or an extension's space, takes the mail's place;
            the mail stays mounted behind it, so a message being written keeps
            what was typed. */}
        <ContactsPane screen={screen} send={send} sendAfterBody={sendAfterBody} runAction={runAction} />
        <ExtensionSpaces spaces={spaces} />
        <main className={'content reading-' + settings.reading_pane} style={mailCovered ? HIDDEN : undefined}>
          <SearchBar
            search={screen.list.search}
            view={screen.view}
            focusRequest={screen.searchFocus}
            selectOnFocus={screen.searchSelectAll}
            send={send}
            onRun={runAction}
            start={
              <ListHeaderStart
                menuButton={menuButton}
                foldersShown={settings.folders_docked}
                onShowFolders={(value) => send({ type: 'SetSetting', change: { key: 'folders_docked', value } })}
                buttons={header.list}
                syncing={screen.status.sync_busy && screen.view.kind !== 'extension'}
                onRun={runAction}
              />
            }
            end={<ViewOptionsButton onOpen={(at) => openMenuAt(at, { type: 'OpenViewOptions' })} />}
          />
          {/* Under the search row, which is the window's title bar. */}
          {screen.authBanner && <AuthBanner banner={screen.authBanner} onPress={() => send({ type: 'ReconnectAccount' })} />}
          <div className="panes">
            <MessageList
              list={screen.list}
              showPreview={settings.show_message_preview}
              density={settings.list_density}
              fontPx={screen.appearance.application_font_px}
              onSelect={(id, mode) => send({ type: 'Select', ids: [id], mode })}
              onOpenWindow={(id) => send({ type: 'Message', id, action: { kind: 'open_window' } })}
              onRunAction={runAction}
              onSetSeen={(id, seen) => send({ type: 'SetSeen', target: { kind: 'message', id }, seen })}
              onSetFlagged={(id, flagged) => send({ type: 'SetFlagged', target: { kind: 'message', id }, flagged })}
              onToggleThread={(id) => send({ type: 'ToggleThread', id })}
              onOpenMenu={(id, at) => {
                setMenuAt(at);
                send({ type: 'OpenRowMenu', id });
              }}
              onSort={(column) => send({ type: 'SortBy', column })}
              onToggle={(active) =>
                screen.view.kind === 'extension' && send({ type: 'ExtensionHeaderToggle', id: screen.view.id, active })
              }
              onMoveColumn={(column, before) => send({ type: 'SetColumns', change: { kind: 'move', column, before } })}
              onResizeColumn={(column, width) => send({ type: 'SetColumns', change: { kind: 'resize', column, width } })}
              onOpenColumnMenu={(at) => {
                setMenuAt(at);
                send({ type: 'OpenColumnMenu' });
              }}
            />
            {!composer?.is_shown && (
              <Reader
                reader={screen.reader}
                placeholder={screen.list.selection.placeholder}
                toolbar={
                  <div className="reader-bar">
                    <MailToolbar
                      label={header.mail_label}
                      buttons={header.mail}
                      onRun={runAction}
                      onOpenMenu={(action, at) => {
                        const opens = BUTTON_MENUS[action];
                        if (opens) openMenuAt(at, opens);
                      }}
                    />
                    <ReaderActions
                      reader={screen.reader}
                      actions={header.message && { icons: header.message, onRun: runAction }}
                      send={send}
                    />
                  </div>
                }
                bars={<ExtensionReaderBars messageId={screen.reader?.id ?? null} />}
                onLoadRemoteImages={(id) => send({ type: 'LoadRemoteImages', id })}
                onAlwaysLoadFrom={(emails) => send({ type: 'AlwaysLoadFrom', emails })}
                senderPopover={contacts.sender}
                send={send}
              />
            )}
            {composer && (
              <Composer
                key={composer.id}
                composer={composer}
                place="inline"
                fontPx={settings.editor_font_size}
                spellCheck={settings.spell_check_inline}
                submit={submit}
                sendAfterBodyRef={sendAfterBodyRef}
              />
            )}
          </div>
        </main>
        <Overlays screen={screen} send={send} sendAfterBody={sendAfterBody} runAction={runAction} menuAt={menuAt} />
      </div>
      <StatusBar status={screen.status} onRun={runAction} onRefreshClock={() => send({ type: 'RefreshClock' })} />
      <ExtensionOverlays />
    </div>
  );
}

/** What lies over the window: toasts, the activity log, a question, the
 * folder dialogs, the Preferences window, the add-account dialog (over the
 * Preferences window, as GNOME presents it), the Rules, shortcuts and About
 * dialogs, the folder picker (over Rules, for Run), the menus and the command
 * palette. */
// eslint-disable-next-line max-lines-per-function
function Overlays({
  screen,
  send,
  sendAfterBody,
  runAction,
  menuAt,
}: {
  screen: Screen;
  send(intent: Intent): void;
  /** Sends after the body being written, as the main window does. */
  sendAfterBody(intent: Intent): void;
  /** Runs an action after the body being written, as the main window does. */
  runAction(id: string): void;
  menuAt: Point;
}) {
  const ipc = useIpc();
  const submit = useCallback((intent: Intent) => ipc.intent(intent), [ipc]);
  const undo = useCallback((id: number) => send({ type: 'UndoToast', id }), [send]);
  const toastAction = useCallback((id: number) => send({ type: 'ToastAction', id }), [send]);
  const dismiss = useCallback((id: number) => send({ type: 'DismissToast', id }), [send]);
  const closeActivity = useCallback(() => send({ type: 'CloseActivityLog' }), [send]);
  const { confirm, picker, folderEditor, activity, addAccount, preferences, menu, palette } = screen;
  // A composer window or a message window shows the toasts about its own message.
  const mainToasts = useMemo(
    () => screen.toasts.filter((toast) => toast.window === null && toast.message_window === null),
    [screen.toasts],
  );
  return (
    <>
      <Toasts toasts={mainToasts} onUndo={undo} onAction={toastAction} onDismiss={dismiss} />
      {activity && (
        <ActivityDialog
          activity={activity}
          onClose={closeActivity}
          onClear={() => send({ type: 'ClearActivityLog' })}
          onCopy={() => send({ type: 'CopyActivityLog' })}
          onSave={() => send({ type: 'SaveActivityLog' })}
          onFilter={(kind, on) => send({ type: 'SetActivityFilter', kind, on })}
        />
      )}
      {confirm && (
        <ConfirmDialog
          key={confirm.id}
          confirm={confirm}
          onAnswer={(accept, date, other = false) => send({ type: 'AnswerConfirm', id: confirm.id, accept, date, other })}
          onPickTime={(choice) => send({ type: 'AnswerDateTime', id: confirm.id, choice })}
          onDescribeTime={(date, time) => send({ type: 'DescribeDateTime', id: confirm.id, date, time })}
        />
      )}
      {screen.sourceViewer && <SourceViewerDialog viewer={screen.sourceViewer} />}
      {folderEditor && (
        <FolderEditorDialog
          key={folderEditor.id}
          editor={folderEditor}
          onToggle={(path) => send({ type: 'ToggleEditorFolder', id: folderEditor.id, path })}
          onAnswer={(answer) =>
            send({
              type: 'AnswerFolderEditor',
              id: folderEditor.id,
              name: answer?.name ?? null,
              parent: answer?.parent ?? null,
            })
          }
        />
      )}
      {preferences && (
        <PreferencesDialog
          key={preferences.id}
          preferences={preferences}
          submit={submit}
          sendAfterBody={sendAfterBody}
          fontPx={screen.settings.editor_font_size}
          spellCheck={screen.settings.spell_check_inline}
        />
      )}
      {addAccount && <AddAccountDialog key={addAccount.id} dialog={addAccount} submit={submit} />}
      {screen.contacts.add_sender && (
        <AddSenderDialog key={screen.contacts.add_sender.id} dialog={screen.contacts.add_sender} send={send} />
      )}
      <RulesDialog screen={screen} send={send} sendAfterBody={sendAfterBody} runAction={runAction} />
      <ShortcutsDialog screen={screen} send={send} />
      <AboutDialog screen={screen} send={send} />
      {picker && (
        <FolderPickerDialog
          key={picker.id}
          picker={picker}
          onFilter={(query) => send({ type: 'FilterPicker', id: picker.id, query })}
          onToggle={(path) => send({ type: 'TogglePickerFolder', id: picker.id, path })}
          onAnswer={(folder) => send({ type: 'AnswerPicker', id: picker.id, folder })}
        />
      )}
      {palette && (
        <CommandPalette
          key={palette.id}
          palette={palette}
          onFilter={(query) => send({ type: 'FilterPalette', id: palette.id, query })}
          onRun={runAction}
          onClose={() => send({ type: 'ClosePalette', id: palette.id })}
        />
      )}
      {menu && (
        <ContextMenu
          menu={menu}
          at={menuAt}
          onRun={runAction}
          onClose={() => send({ type: 'CloseMenu' })}
        />
      )}
    </>
  );
}
