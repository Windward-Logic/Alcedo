import { useEffect } from 'react';

import type { Intent } from './bindings/Intent';
import { AppRail } from './components/AppRail';
import { FolderPane } from './components/FolderPane';
import { MessageList } from './components/MessageList';
import { Reader } from './components/Reader';
import { StatusBar } from './components/StatusBar';
import { t } from './i18n/t';
import { sendIntent, useIpc } from './ipc/context';
import type { Screen } from './state/screen';
import { useScreen } from './state/useScreen';
import { watchTheme } from './theme';
import { watchWindowFrame } from './windowFrame';

export function App() {
  const ipc = useIpc();
  const screen = useScreen(ipc);
  useEffect(() => watchTheme((paint) => sendIntent(ipc, { type: 'SetTheme', paint })), [ipc]);
  useEffect(() => watchWindowFrame(ipc), [ipc]);
  if (!screen) return <div className="starting">{t('Loading…')}</div>;
  return <MainWindow screen={screen} send={(intent) => sendIntent(ipc, intent)} />;
}

function MainWindow({ screen, send }: { screen: Screen; send(intent: Intent): void }) {
  const { settings } = screen;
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
              onOpen={(id) => send({ type: 'OpenMessage', id })}
              onStep={(step) => send({ type: 'OpenAdjacent', step })}
            />
            <Reader
              reader={screen.reader}
              onLoadRemoteImages={(id) => send({ type: 'LoadRemoteImages', id })}
              onAlwaysLoadFrom={(emails) => send({ type: 'AlwaysLoadFrom', emails })}
            />
          </div>
        </main>
      </div>
      <StatusBar status={screen.status} />
    </div>
  );
}
