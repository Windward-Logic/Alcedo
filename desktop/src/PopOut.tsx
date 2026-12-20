// A message written in a window of its own (GNOME's detached composer). The
// same composer as in the main window, with its own question and toasts and
// none of the main window's keys. Rust keeps one screen for every window;
// this page shows the one message its window is for.
import { useCallback, useRef } from 'react';

import type { Intent } from './bindings/Intent';
import { Composer } from './components/Composer';
import { ConfirmDialog } from './components/ConfirmDialog';
import { PlainTitleBar } from './components/TitleBar';
import { Toasts } from './components/Toasts';
import { t } from './i18n/t';
import { sendIntent, useIpc } from './ipc/context';
import { useRefuseStrayDrops } from './state/dragMessages';
import { useScreen } from './state/useScreen';
import { ThemeContext, useAppearance } from './theme';

export function PopOutApp({ composer: id }: { composer: number }) {
  const ipc = useIpc();
  const screen = useScreen(ipc);
  const submit = useCallback((intent: Intent) => ipc.intent(intent), [ipc]);
  const send = useCallback((intent: Intent) => sendIntent(ipc, intent), [ipc]);
  // What the answer to a question or a toast may rewrite or send (a format
  // change, an Undo) goes after the body as typed, in the composer's own
  // order, as the main window does (`App.tsx`). The composer's buttons and the
  // window's close already do.
  const sendAfterBodyRef = useRef<((intent: Intent) => void) | null>(null);
  const sendAfterBody = useCallback(
    (intent: Intent) => (sendAfterBodyRef.current ? sendAfterBodyRef.current(intent) : send(intent)),
    [send],
  );
  const undo = useCallback((toast: number) => sendAfterBody({ type: 'UndoToast', id: toast }), [sendAfterBody]);
  const toastAction = useCallback((toast: number) => sendAfterBody({ type: 'ToastAction', id: toast }), [sendAfterBody]);
  const dismiss = useCallback((toast: number) => send({ type: 'DismissToast', id: toast }), [send]);
  useRefuseStrayDrops();
  // The main window tells Rust the system's theme; every window applies
  // what Rust answers.
  useAppearance(screen?.appearance);
  if (!screen) {
    return (
      <div className="window">
        <PlainTitleBar />
        <div className="starting">{t('Loading…')}</div>
      </div>
    );
  }
  // Gone once it is sent or discarded; Rust closes the window then.
  const composer = screen.windows.find((open) => open.id === id);
  if (!composer) return <div className="starting" />;
  const { confirm } = composer;
  return (
    <ThemeContext.Provider value={screen.appearance.theme}>
      <div className="window popout">
        <Composer
          key={composer.id}
          composer={composer}
          place="window"
          fontPx={screen.settings.editor_font_size}
          spellCheck={screen.settings.spell_check_inline}
          submit={submit}
          sendAfterBodyRef={sendAfterBodyRef}
        />
        <Toasts toasts={screen.toasts.filter((toast) => toast.window === id)} onUndo={undo} onAction={toastAction} onDismiss={dismiss} />
        {confirm && (
          <ConfirmDialog
            key={confirm.id}
            confirm={confirm}
            onAnswer={(accept, date, other = false) => sendAfterBody({ type: 'AnswerConfirm', id: confirm.id, accept, date, other })}
            onPickTime={(choice) => sendAfterBody({ type: 'AnswerDateTime', id: confirm.id, choice })}
            onDescribeTime={(date, time) => sendAfterBody({ type: 'DescribeDateTime', id: confirm.id, date, time })}
          />
        )}
      </div>
    </ThemeContext.Provider>
  );
}
