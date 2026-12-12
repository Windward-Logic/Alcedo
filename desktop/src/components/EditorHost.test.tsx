import { render } from '@testing-library/react';
import { createRef } from 'react';

import { EDITOR_FRAME_SANDBOX, EditorHost, type EditorHandle } from './EditorHost';

const SRC = 'alcedo-mail://localhost/compose/4';

function frameWindowOf(container: HTMLElement): Window {
  const frame = container.querySelector('iframe');
  if (!frame?.contentWindow) throw new Error('no editor frame');
  return frame.contentWindow;
}

function post(data: unknown, source: Window | null, origin = 'alcedo-mail://localhost') {
  window.dispatchEvent(new MessageEvent('message', { data, origin, source }));
}

describe('EditorHost', () => {
  it('shows the editor page in a frame with scripts and its own origin only', () => {
    const { container } = render(<EditorHost src={SRC} />);
    const frame = container.querySelector('iframe')!;
    expect(frame.getAttribute('src')).toBe(SRC);
    expect(frame.getAttribute('sandbox')).toBe(EDITOR_FRAME_SANDBOX);
    expect(EDITOR_FRAME_SANDBOX.split(' ').sort()).toEqual(['allow-same-origin', 'allow-scripts']);
    expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
  });

  it('passes on ready and html from its frame and nothing from elsewhere', () => {
    const onReady = vi.fn();
    const onHtml = vi.fn();
    const { container } = render(<EditorHost src={SRC} onReady={onReady} onHtml={onHtml} />);
    const frame = frameWindowOf(container);
    post({ type: 'ready' }, window);
    post({ type: 'html', html: 'forged' }, window);
    post({ type: 'html', html: 'forged' }, frame, 'tauri://localhost');
    expect(onReady).not.toHaveBeenCalled();
    expect(onHtml).not.toHaveBeenCalled();
    post({ type: 'ready' }, frame);
    post({ type: 'html', html: '<p>typed</p>' }, frame);
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(onHtml).toHaveBeenCalledWith('<p>typed</p>');
  });

  it('sends GNOME’s calls to its frame, at the frame’s exact origin', async () => {
    const ref = createRef<EditorHandle>();
    const { container } = render(<EditorHost src={SRC} ref={ref} />);
    const frame = frameWindowOf(container);
    const posted = vi.spyOn(frame, 'postMessage').mockImplementation(() => undefined);
    post({ type: 'ready' }, frame);
    ref.current!.exec('bold');
    ref.current!.setHtml('<p>x</p>', true);
    ref.current!.placeCaretAt(3, 4);
    const html = ref.current!.getHtml();
    expect(posted.mock.calls).toEqual([
      [{ type: 'call', id: 1, name: 'exec', args: ['bold', null] }, 'alcedo-mail://localhost'],
      [{ type: 'call', id: 2, name: 'setHtml', args: ['<p>x</p>', true] }, 'alcedo-mail://localhost'],
      [{ type: 'call', id: 3, name: 'placeCaretAt', args: [3, 4] }, 'alcedo-mail://localhost'],
      [{ type: 'call', id: 4, name: 'getHtml', args: [] }, 'alcedo-mail://localhost'],
    ]);
    post({ type: 'result', id: 4, value: '<p>x</p>' }, frame);
    await expect(html).resolves.toBe('<p>x</p>');
  });

  it('stops listening when it goes away', () => {
    const onHtml = vi.fn();
    const { container, unmount } = render(<EditorHost src={SRC} onHtml={onHtml} />);
    const frame = frameWindowOf(container);
    unmount();
    post({ type: 'html', html: 'late' }, frame);
    expect(onHtml).not.toHaveBeenCalled();
  });
});
