// Test-only page for `e2e/editor-guard.mjs`: the real EditorHost with its
// frame, and a second editor frame on the same origin that plays the
// intruder. Built into debug builds only (`vite.config.ts`, TAURI_ENV_DEBUG);
// `e2e/check-release.sh` proves a release build does not hold it.
import { StrictMode, useEffect, useRef } from 'react';
import { createRoot } from 'react-dom/client';

import { EDITOR_FRAME_SANDBOX, EditorHost, type EditorHandle } from '../components/EditorHost';

const MAIL_ORIGIN = navigator.userAgent.includes('Windows') ? 'http://alcedo-mail.localhost' : 'alcedo-mail://localhost';

/** What the page accepted from the editor, in order, for the check to read. */
const accepted: unknown[] = [];

function record(event: unknown) {
  accepted.push(event);
  const log = document.getElementById('accepted');
  if (log) log.textContent = JSON.stringify(accepted);
}

declare global {
  interface Window {
    alcedoEditorHarness?: { editor(): EditorHandle | null };
  }
}

function Harness() {
  const editor = useRef<EditorHandle>(null);
  useEffect(() => {
    window.alcedoEditorHarness = { editor: () => editor.current };
  }, []);
  return (
    <>
      <EditorHost
        ref={editor}
        src={`${MAIL_ORIGIN}/compose/1`}
        fontPx={18}
        onReady={() => record({ type: 'ready' })}
        onHtml={(html) => record({ type: 'html', html })}
      />
      <iframe id="intruder" title="intruder" src={`${MAIL_ORIGIN}/compose/2`} sandbox={EDITOR_FRAME_SANDBOX} />
      <pre id="accepted">[]</pre>
    </>
  );
}

const root = document.getElementById('root');
if (!root) throw new Error('editor-harness.html has no #root');
createRoot(root).render(
  <StrictMode>
    <Harness />
  </StrictMode>,
);
