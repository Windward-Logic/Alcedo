// A message open in a window of its own (GNOME's message window). The same
// reader as the main window's, with its own question, source dialog and
// toasts. Rust keeps one screen for every window; this page shows the one
// message its window is for. Its toolbar, toasts and question are its own.
import { useCallback } from 'react';

import type { Intent } from './bindings/Intent';
import type { MessageAction } from './bindings/MessageAction';
import { ConfirmDialog } from './components/ConfirmDialog';
import { MessageToolbar } from './components/MessageToolbar';
import { Reader } from './components/Reader';
import { ReaderActions } from './components/ReaderActions';
import { SourceViewerDialog } from './components/SourceViewerDialog';
import { PlainTitleBar, TitleBar } from './components/TitleBar';
import { Toasts } from './components/Toasts';
import { t } from './i18n/t';
import { sendIntent, useIpc } from './ipc/context';
import { useRefuseStrayDrops } from './state/dragMessages';
import { useScreen } from './state/useScreen';
import { ThemeContext, useAppearance } from './theme';

export function MessageWindowApp({ message }: { message: number }) {
  const ipc = useIpc();
  const screen = useScreen(ipc);
  const send = useCallback((intent: Intent) => sendIntent(ipc, intent), [ipc]);
  const undo = useCallback((toast: number) => send({ type: 'UndoToast', id: toast }), [send]);
  const toastAction = useCallback((toast: number) => send({ type: 'ToastAction', id: toast }), [send]);
  const dismiss = useCallback((toast: number) => send({ type: 'DismissToast', id: toast }), [send]);
  useRefuseStrayDrops();
  useAppearance(screen?.appearance);
  if (!screen) {
    return (
      <div className="window">
        <PlainTitleBar />
        <div className="starting">{t('Loading…')}</div>
      </div>
    );
  }
  // Gone once its message leaves; Rust closes the window then.
  const open = screen.messageWindows.find((window) => window.id === message);
  if (!open) return <div className="starting" />;
  const { confirm, source_viewer: sourceViewer, toolbar } = open;
  const run = (action: MessageAction) => send({ type: 'Message', id: message, action });
  return (
    <ThemeContext.Provider value={screen.appearance.theme}>
      <div className="window message-window">
        <TitleBar className="message-window-bar">
          <MessageToolbar buttons={toolbar} onRun={run} />
          <ReaderActions reader={open.reader} send={send} />
        </TitleBar>
        <Reader
          reader={open.reader}
          onLoadRemoteImages={(id) => send({ type: 'LoadRemoteImages', id })}
          onAlwaysLoadFrom={(emails) => send({ type: 'AlwaysLoadFrom', emails })}
          send={send}
        />
        <Toasts toasts={screen.toasts.filter((toast) => toast.message_window === message)} onUndo={undo} onAction={toastAction} onDismiss={dismiss} />
        {confirm && (
          <ConfirmDialog
            key={confirm.id}
            confirm={confirm}
            onAnswer={(accept, date, other = false) => send({ type: 'AnswerConfirm', id: confirm.id, accept, date, other })}
            onPickTime={(choice) => send({ type: 'AnswerDateTime', id: confirm.id, choice })}
            onDescribeTime={(date, time) => send({ type: 'DescribeDateTime', id: confirm.id, date, time })}
          />
        )}
        {sourceViewer && <SourceViewerDialog viewer={sourceViewer} />}
      </div>
    </ThemeContext.Provider>
  );
}
