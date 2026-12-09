// Rounded bottom window corners on Linux: Rust says when the window floats
// freely (rounded) or fills an edge (square), and the page shapes its root to
// match the frame GTK draws around it.
import type { Ipc, WindowFrame } from './ipc/types';

/** Marks `root` rounded or square; the stylesheet does the drawing. */
export function applyWindowFrame(frame: WindowFrame, root: HTMLElement = document.documentElement): void {
  root.dataset.frame = frame.rounded ? 'rounded' : 'square';
  root.style.setProperty('--window-radius', `${frame.radius_px}px`);
}

/** Keeps `root` in step with the window; returns a function that stops it. */
export function watchWindowFrame(ipc: Ipc, root: HTMLElement = document.documentElement): () => void {
  let stopped = false;
  let stopListening: (() => void) | undefined;
  const apply = (frame: WindowFrame) => {
    if (!stopped) applyWindowFrame(frame, root);
  };
  // Listen first, then ask, so a change in between is not lost.
  void ipc
    .onWindowFrame(apply)
    .then((stop) => {
      if (stopped) stop();
      else stopListening = stop;
      return ipc.windowFrame();
    })
    .then(apply)
    .catch((err: unknown) => console.warn('window corners stay square', err));
  return () => {
    stopped = true;
    stopListening?.();
  };
}
