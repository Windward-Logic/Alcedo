import { render } from '@testing-library/react';
import { createRef } from 'react';

import { ThemeContext } from '../theme';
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
    const { container } = render(<EditorHost src={SRC} fontPx={14} />);
    const frame = container.querySelector('iframe')!;
    expect(frame.getAttribute('src')).toBe(SRC);
    expect(frame.getAttribute('sandbox')).toBe(EDITOR_FRAME_SANDBOX);
    expect(EDITOR_FRAME_SANDBOX.split(' ').sort()).toEqual(['allow-same-origin', 'allow-scripts']);
    expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
  });

  it('passes on ready and html from its frame and nothing from elsewhere', () => {
    const onReady = vi.fn();
    const onHtml = vi.fn();
    const { container } = render(<EditorHost src={SRC} fontPx={14} onReady={onReady} onHtml={onHtml} />);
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
    const { container } = render(<EditorHost src={SRC} fontPx={14} ref={ref} />);
    const frame = frameWindowOf(container);
    const posted = vi.spyOn(frame, 'postMessage').mockImplementation(() => undefined);
    post({ type: 'ready' }, frame);
    posted.mockClear();
    ref.current!.exec('bold');
    ref.current!.setHtml('<p>x</p>', true);
    ref.current!.placeCaretAt(3, 4);
    const html = ref.current!.getHtml();
    expect(posted.mock.calls).toEqual([
      [{ type: 'call', id: 7, name: 'exec', args: ['bold', null] }, 'alcedo-mail://localhost'],
      [{ type: 'call', id: 8, name: 'setHtml', args: ['<p>x</p>', true] }, 'alcedo-mail://localhost'],
      [{ type: 'call', id: 9, name: 'placeCaretAt', args: [3, 4] }, 'alcedo-mail://localhost'],
      [{ type: 'call', id: 10, name: 'getHtml', args: [] }, 'alcedo-mail://localhost'],
    ]);
    post({ type: 'result', id: 10, value: '<p>x</p>' }, frame);
    await expect(html).resolves.toBe('<p>x</p>');
  });

  it('gives the frame the theme, text size and spell checking once it is ready, and again when they change', () => {
    const { container, rerender } = render(<EditorHost src={SRC} fontPx={16} />);
    const frame = frameWindowOf(container);
    const posted = vi.spyOn(frame, 'postMessage').mockImplementation(() => undefined);
    const looks = () =>
      posted.mock.calls.map(([message]) => {
        const { name, args } = message as { name: string; args: unknown[] };
        return [name, ...args];
      });
    expect(looks()).toEqual([]);
    post({ type: 'ready' }, frame);
    expect(looks().slice(-3)).toEqual([
      ['setTheme', false],
      ['setFontSize', 16],
      ['setSpellCheck', true],
    ]);
    posted.mockClear();
    rerender(<EditorHost src={SRC} fontPx={20} spellCheck={false} />);
    expect(looks()).toEqual([
      ['setTheme', false],
      ['setFontSize', 20],
      ['setSpellCheck', false],
    ]);
  });

  it("takes the window's theme from Rust, not from the system", () => {
    // The system says dark; Rust said light, then dark.
    const system = vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: true } as MediaQueryList);
    const inTheme = (theme: 'light' | 'dark') => (
      <ThemeContext.Provider value={theme}>
        <EditorHost src={SRC} fontPx={14} />
      </ThemeContext.Provider>
    );
    const { container, rerender } = render(inTheme('light'));
    const frame = frameWindowOf(container);
    const posted = vi.spyOn(frame, 'postMessage').mockImplementation(() => undefined);
    const themes = () =>
      posted.mock.calls
        .map(([message]) => message as { name: string; args: unknown[] })
        .filter((message) => message.name === 'setTheme')
        .map((message) => message.args[0]);
    post({ type: 'ready' }, frame);
    expect(themes().length).toBeGreaterThan(0);
    expect(new Set(themes())).toEqual(new Set([false]));
    posted.mockClear();
    rerender(inTheme('dark'));
    expect(themes()).toEqual([true]);
    system.mockRestore();
  });

  it('passes on the keys the page acts on, and no other', () => {
    const onKey = vi.fn();
    const { container } = render(<EditorHost src={SRC} fontPx={14} onKey={onKey} />);
    const frame = frameWindowOf(container);
    post({ type: 'ready' }, frame);
    post({ type: 'key', key: 'link' }, frame);
    post({ type: 'key', key: 'send' }, frame);
    post({ type: 'key', key: 'escape' }, window);
    post({ type: 'key', key: 'quit' }, frame);
    post({ type: 'key', key: { toString: () => 'link' } }, frame);
    expect(onKey.mock.calls).toEqual([['link'], ['send']]);
  });

  it('stops listening when it goes away', () => {
    const onHtml = vi.fn();
    const { container, unmount } = render(<EditorHost src={SRC} fontPx={14} onHtml={onHtml} />);
    const frame = frameWindowOf(container);
    unmount();
    post({ type: 'html', html: 'late' }, frame);
    expect(onHtml).not.toHaveBeenCalled();
  });
});
