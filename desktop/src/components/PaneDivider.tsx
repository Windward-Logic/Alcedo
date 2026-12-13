import { type KeyboardEvent, type MouseEvent as ReactMouseEvent } from 'react';

import { t } from '../i18n/t';

interface Props {
  /** The width on screen now. */
  width: number;
  /** The limits Rust gives; Rust clamps what is sent again. */
  min: number;
  max: number;
  /** While the drag runs: the width to draw. */
  onPreview(width: number): void;
  /** The drag ended (or a key moved the divider): the width to keep. */
  onCommit(width: number): void;
  /** The drag was lost (the window lost the pointer): back to the kept width. */
  onCancel(): void;
}

/** How far one arrow key moves the divider. */
const KEY_STEP = 16;

/** The folder pane's right edge, dragged to change its width (GNOME's paned
 * handle). One width is sent when the drag ends, not one per move. */
export function PaneDivider({ width, min, max, onPreview, onCommit, onCancel }: Props) {
  const within = (value: number) => Math.min(max, Math.max(min, Math.round(value)));

  const startDrag = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const startX = event.clientX;
    const widthAt = (x: number) => within(width + x - startX);
    const move = (e: MouseEvent) => onPreview(widthAt(e.clientX));
    const stop = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', finish);
      window.removeEventListener('blur', cancel);
      document.body.classList.remove('pane-resizing');
    };
    const finish = (e: MouseEvent) => {
      stop();
      onCommit(widthAt(e.clientX));
    };
    const cancel = () => {
      stop();
      onCancel();
    };
    document.body.classList.add('pane-resizing');
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', finish);
    // The button may be let go outside the window, with no mouseup here.
    window.addEventListener('blur', cancel);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = { ArrowLeft: -KEY_STEP, ArrowRight: KEY_STEP }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    onCommit(within(width + step));
  };

  return (
    <div
      className="pane-divider"
      role="separator"
      aria-orientation="vertical"
      aria-label={t('Folder pane width')}
      aria-valuenow={width}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      onMouseDown={startDrag}
      onKeyDown={onKeyDown}
    />
  );
}
