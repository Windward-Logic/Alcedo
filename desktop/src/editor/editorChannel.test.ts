import editorScript from '../../../data/resources/compose/editor.js?raw';

import { EDITOR_CALLS, EditorChannel, type EditorEvent, frameOrigin } from './editorChannel';

const SRC = 'alcedo-mail://localhost/compose/1';
const ORIGIN = 'alcedo-mail://localhost';

/** A stand-in for the frame's window: records what the page posts to it. */
function fakeFrame() {
  const posted: { message: unknown; targetOrigin: string }[] = [];
  const frame = { postMessage: (message: unknown, targetOrigin: string) => posted.push({ message, targetOrigin }) };
  return { frame: frame as unknown as Window, posted };
}

function setup() {
  const { frame, posted } = fakeFrame();
  const events: EditorEvent[] = [];
  const channel = new EditorChannel(SRC, () => frame, (event) => events.push(event));
  const from = (data: unknown, source: unknown = frame, origin = ORIGIN) =>
    channel.receive(new MessageEvent('message', { data, origin, source: source as Window }));
  return { channel, frame, posted, events, from };
}

describe('frameOrigin', () => {
  it('names a custom scheme frame by scheme and host, as its messages do', () => {
    expect(frameOrigin(SRC)).toBe(ORIGIN);
    expect(frameOrigin('http://alcedo-mail.localhost/compose/9')).toBe('http://alcedo-mail.localhost');
  });
});

describe('the editor page', () => {
  it('accepts exactly the calls the host makes', () => {
    const table = /var HOST_CALLS = \{([^}]*)\}/.exec(editorScript)?.[1] ?? '';
    const accepted = Array.from(table.matchAll(/(\w+): 1/g), (match) => match[1]);
    expect(accepted).toEqual([...EDITOR_CALLS]);
  });
});

describe('EditorChannel', () => {
  it('takes the editor frame’s messages from its origin', () => {
    const { events, from } = setup();
    from({ type: 'ready' });
    from({ type: 'html', html: '<b>hi</b>' });
    expect(events).toEqual([{ type: 'ready' }, { type: 'html', html: '<b>hi</b>' }]);
  });

  it('ignores a message from another window, even on the editor’s origin', () => {
    const { events, from } = setup();
    const other = fakeFrame().frame;
    from({ type: 'html', html: 'forged' }, other);
    from({ type: 'html', html: 'forged' }, window);
    from({ type: 'html', html: 'forged' }, null);
    expect(events).toEqual([]);
  });

  it('ignores the editor frame’s window when the origin is not the editor’s', () => {
    const { events, from } = setup();
    for (const origin of ['tauri://localhost', 'null', 'http://alcedo-mail.localhost', 'alcedo-mail://evil']) {
      from({ type: 'html', html: 'forged' }, undefined, origin);
    }
    expect(events).toEqual([]);
  });

  it('takes a pasted picture as the file itself, and nothing else in its place', () => {
    const { events, from } = setup();
    const image = new Blob(['x'], { type: 'image/png' });
    from({ type: 'image', image });
    from({ type: 'image', image: 'bytes' });
    from({ type: 'image', image: [1, 2, 3] });
    expect(events).toEqual([{ type: 'image', image }]);
  });

  it('ignores messages of any other shape', () => {
    const { events, from } = setup();
    for (const data of ['ready', null, { type: 'html' }, { type: 'html', html: 3 }, { type: 'call', name: 'x' }]) {
      from(data);
    }
    expect(events).toEqual([]);
  });

  it('holds calls until the editor is ready, then posts them in order to its exact origin', () => {
    const { channel, posted, from } = setup();
    void channel.call('setHtml', '<p>a</p>', false);
    void channel.call('focus');
    expect(posted).toEqual([]);
    from({ type: 'ready' });
    expect(posted).toEqual([
      { message: { type: 'call', id: 1, name: 'setHtml', args: ['<p>a</p>', false] }, targetOrigin: ORIGIN },
      { message: { type: 'call', id: 2, name: 'focus', args: [] }, targetOrigin: ORIGIN },
    ]);
  });

  it('answers a call with the result the editor sends for its id', async () => {
    const { channel, from } = setup();
    from({ type: 'ready' });
    const html = channel.call('getHtml');
    from({ type: 'result', id: 1, value: '<div>body</div>' });
    await expect(html).resolves.toBe('<div>body</div>');
  });

  it('does not let another window answer a call', async () => {
    const { channel, from } = setup();
    from({ type: 'ready' });
    const html = channel.call('getHtml');
    from({ type: 'result', id: 1, value: 'forged' }, fakeFrame().frame);
    from({ type: 'result', id: 1, value: 'real' });
    await expect(html).resolves.toBe('real');
  });

  it('fails what is still waiting when the frame goes or loads again', async () => {
    const { channel, from } = setup();
    from({ type: 'ready' });
    const first = channel.call('getHtml');
    from({ type: 'ready' });
    await expect(first).rejects.toThrow('the editor closed');
    const second = channel.call('getHtml');
    channel.reset();
    await expect(second).rejects.toThrow('the editor closed');
  });
});
