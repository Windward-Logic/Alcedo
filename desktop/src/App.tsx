import { useCallback, useEffect } from 'react';

import type { ActionDto } from './bindings/ActionDto';
import type { Intent } from './bindings/Intent';
import { AppRail } from './components/AppRail';
import { ConfirmDialog } from './components/ConfirmDialog';
import { FolderPane } from './components/FolderPane';
import { MessageList } from './components/MessageList';
import { Reader } from './components/Reader';
import { StatusBar } from './components/StatusBar';
import { Toasts } from './components/Toasts';
import { t } from './i18n/t';
import { sendIntent, useIpc } from './ipc/context';
import type { Screen } from './state/screen';
import { useShortcuts } from './state/shortcuts';
import { useScreen } from './state/useScreen';
import { watchTheme } from './theme';
import { watchWindowFrame } from './windowFrame';

export function App() {
  const ipc = useIpc();
  const screen = useScreen(ipc);
  useEffect(() => watchTheme((paint) => sendIntent(ipc, { type: 'SetTheme', paint })), [ipc]);
  useEffect(() => watchWindowFrame(ipc), [ipc]);
  const send = useCallback((intent: Intent) => sendIntent(ipc, intent), [ipc]);
  if (!screen) return <div className="starting">{t('Loading…')}</div>;
  return <MainWindow screen={screen} send={send} />;
}

/** While a question waits, keys answer it and nothing else. */
const NO_ACTIONS: ActionDto[] = [];

function MainWindow({ screen, send }: { screen: Screen; send(intent: Intent): void }) {
  const { settings } = screen;
  const runAction = useCallback((id: string) => send({ type: 'RunAction', id }), [send]);
  useShortcuts(screen.confirm ? NO_ACTIONS : screen.actions, runAction);
  return (
    <div className="window">
      <div className="window-body">
        <AppRail />
        <FolderPane
          accounts={screen.accounts}
          trees={screen.folderTrees}
          view={screen.view}
          width={settings.folder_pane_width}
          onSelect={(view) => send({ type: 'SelectView', view })}
          onToggleFolder={(account, path) => send({ type: 'ToggleFolder', account, path })}
          onToggleAccount={(account) => send({ type: 'ToggleAccount', account })}
        />
        <main className={'content reading-' + settings.reading_pane}>
          {screen.authRequired.map((notice) => (
            <div key={notice.account} className="banner warning" role="alert">
              {t('{account}: {message}', { account: notice.account_label, message: notice.message })}
            </div>
          ))}
          {screen.error && (
            <div className="banner error" role="alert">
              {screen.error}
            </div>
          )}
          <div className="panes">
            <MessageList
              list={screen.list}
              showPreview={settings.show_message_preview}
              density={settings.list_density}
              onSelect={(id, mode) => send({ type: 'Select', ids: [id], mode })}
              onSetSeen={(id, seen) => send({ type: 'SetSeen', target: { kind: 'message', id }, seen })}
              onSetFlagged={(id, flagged) => send({ type: 'SetFlagged', target: { kind: 'message', id }, flagged })}
            />
            <Reader
              reader={screen.reader}
              placeholder={screen.list.selection.placeholder}
              onLoadRemoteImages={(id) => send({ type: 'LoadRemoteImages', id })}
              onAlwaysLoadFrom={(emails) => send({ type: 'AlwaysLoadFrom', emails })}
            />
          </div>
        </main>
        <Overlays screen={screen} send={send} />
      </div>
      <StatusBar status={screen.status} />
    </div>
  );
}

/** What lies over the window: the toasts and the question being asked. */
function Overlays({ screen, send }: { screen: Screen; send(intent: Intent): void }) {
  const undo = useCallback(() => send({ type: 'Undo' }), [send]);
  const dismiss = useCallback((id: number) => send({ type: 'DismissToast', id }), [send]);
  const { confirm } = screen;
  return (
    <>
      <Toasts toasts={screen.toasts} onUndo={undo} onDismiss={dismiss} />
      {confirm && <ConfirmDialog confirm={confirm} onAnswer={(accept) => send({ type: 'AnswerConfirm', id: confirm.id, accept })} />}
    </>
  );
}
