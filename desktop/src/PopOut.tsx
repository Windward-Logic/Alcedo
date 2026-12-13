// A message written in a window of its own (GNOME's detached composer). The
// same composer as in the main window, with its own question and toasts and
// none of the main window's keys. Rust keeps one screen for every window;
// this page shows the one message its window is for.
import { useCallback } from 'react';

import type { Intent } from './bindings/Intent';
import { Composer } from './components/Composer';
import { ConfirmDialog } from './components/ConfirmDialog';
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
  const undo = useCallback((toast: number) => send({ type: 'UndoToast', id: toast }), [send]);
  const toastAction = useCallback((toast: number) => send({ type: 'ToastAction', id: toast }), [send]);
  const dismiss = useCallback((toast: number) => send({ type: 'DismissToast', id: toast }), [send]);
  useRefuseStrayDrops();
  // The main window tells Rust the system's theme; every window applies
  // what Rust answers.
  useAppearance(screen?.appearance);
  if (!screen) return <div className="starting">{t('Loading…')}</div>;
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
        />
        <Toasts toasts={screen.toasts.filter((toast) => toast.window === id)} onUndo={undo} onAction={toastAction} onDismiss={dismiss} />
        {confirm && (
          <ConfirmDialog
            key={confirm.id}
            confirm={confirm}
            onAnswer={(accept, date, other = false) => send({ type: 'AnswerConfirm', id: confirm.id, accept, date, other })}
          />
        )}
      </div>
    </ThemeContext.Provider>
  );
}
