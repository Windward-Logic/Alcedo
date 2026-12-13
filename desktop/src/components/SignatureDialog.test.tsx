import { act, render } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { Intent } from '../bindings/Intent';
import type { SignatureDialogDto } from '../bindings/SignatureDialogDto';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { SignatureDialog } from './SignatureDialog';

const dialog: SignatureDialogDto = {
  id: 7,
  editor_url: 'http://alcedo-mail.localhost/compose/7',
  revision: 0,
  html: '<p>carol</p>',
  preview: 'Hi,\n-- \ncarol',
  inline_request: 0,
  inline_images: [],
  max_pasted_image_bytes: 4,
  toast: null,
  labels: { title: 'Signature', cancel: 'Cancel', save: 'Save', close: 'Close', plain_text_mail: 'Plain text mail', preview: 'Preview' },
};

/** The picture the editor frame reports as pasted. */
function pasteInFrame(image: Blob) {
  const frame = document.querySelector('iframe')?.contentWindow;
  if (!frame) throw new Error('no editor frame');
  act(() => {
    window.dispatchEvent(
      new MessageEvent('message', { data: { type: 'image', image }, origin: 'http://alcedo-mail.localhost', source: frame }),
    );
  });
}

function renderDialog() {
  const fake = fakeIpc();
  const sent: Intent[] = [];
  render(
    <IpcContext.Provider value={fake.ipc}>
      <SignatureDialog dialog={dialog} fontPx={14} spellCheck send={(intent) => sent.push(intent)} />
    </IpcContext.Provider>,
  );
  return { fake, sent };
}

describe('SignatureDialog', () => {
  it('sends a pasted picture to Rust as raw bytes, with the dialog it is for', async () => {
    const { fake, sent } = renderDialog();
    pasteInFrame(new Blob(['abc'], { type: 'image/png' }));
    await vi.waitFor(() => expect(fake.ipc.attachPasted).toHaveBeenCalledTimes(1));
    const [target, bytes] = fake.ipc.attachPasted.mock.calls[0] ?? [];
    expect(target).toBe(7);
    expect(bytes).toBeInstanceOf(Uint8Array);
    expect(bytes?.length).toBe(3);
    expect(sent).toEqual([]);
  });

  it('tells Rust, and sends no bytes, when the picture is over the limit', async () => {
    const { fake, sent } = renderDialog();
    pasteInFrame(new Blob(['abcde'], { type: 'image/png' }));
    await vi.waitFor(() => expect(sent).toEqual([{ type: 'PastedImageTooLarge', id: 7 }]));
    expect(fake.ipc.attachPasted).not.toHaveBeenCalled();
  });
});
