import { type CSSProperties, type KeyboardEvent, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

/** GTK's colour chooser palette (the GNOME colours, light to dark per hue,
 * then greys), which GNOME's "Chip color" dialog offers first. */
const PALETTE: readonly string[][] = [
  ['#99c1f1', '#62a0ea', '#3584e4', '#1c71d8', '#1a5fb4'],
  ['#8ff0a4', '#57e389', '#33d17a', '#2ec27e', '#26a269'],
  ['#f9f06b', '#f8e45c', '#f6d32d', '#f5c211', '#e5a50a'],
  ['#ffbe6f', '#ffa348', '#ff7800', '#e66100', '#c64600'],
  ['#f66151', '#ed333b', '#e01b24', '#c01c28', '#a51d2d'],
  ['#dc8add', '#c061cb', '#9141ac', '#813d9c', '#613583'],
  ['#cdab8f', '#b5835a', '#986a44', '#865e3c', '#63452c'],
  ['#ffffff', '#f6f5f4', '#deddda', '#c0bfbc', '#9a9996'],
  ['#77767b', '#5e5c64', '#3d3846', '#241f31', '#000000'],
];

const HEX = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i;

interface Props {
  /** `#rrggbb`. */
  color: string;
  /** The chooser's title ("Chip color"). */
  title: string;
  /** The label of the field for any other colour. */
  customLabel: string;
  onChoose(color: string): void;
}

/** A colour button, as GTK's: a swatch that opens a chooser with the GNOME
 * palette and a field for any `#rrggbb`. Not the browser's colour input,
 * which a test cannot drive and which looks like no GNOME dialog. */
// eslint-disable-next-line max-lines-per-function
export function ColorButton({ color, title, customLabel, onChoose }: Props) {
  const [open, setOpen] = useState(false);
  const [custom, setCustom] = useState(color);
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<CSSProperties>({ visibility: 'hidden' });
  const shut = () => {
    setOpen(false);
    button.current?.focus();
  };
  const choose = (chosen: string) => {
    shut();
    if (chosen.toLowerCase() !== color.toLowerCase()) onChoose(chosen);
  };
  // Keys in the chooser reach here too (React passes them through the portal).
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      shut();
    } else if (event.key === 'Tab' && open) {
      // Tab moves between the swatches and the field; it does not leave.
      event.preventDefault();
      const stops = Array.from(panel.current?.querySelectorAll<HTMLElement>('button, input') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };
  // As a GTK popover, it lies on the window under the button, or above it
  // when the window ends.
  useLayoutEffect(() => {
    if (!open) return;
    const placePanel = () => {
      if (!button.current || !panel.current) return;
      const at = button.current.getBoundingClientRect();
      const height = panel.current.offsetHeight;
      const right = window.innerWidth - at.right;
      const below = at.bottom + 6;
      setPlace(below + height <= window.innerHeight ? { top: below, right } : { top: Math.max(4, at.top - 6 - height), right });
    };
    placePanel();
    panel.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus({ preventScroll: true });
    window.addEventListener('resize', placePanel);
    return () => window.removeEventListener('resize', placePanel);
  }, [open]);
  const isValid = HEX.test(custom.trim());
  return (
    <div className="color-button-box" onKeyDown={onKeyDown}>
      <button
        type="button"
        className="color-button"
        ref={button}
        aria-label={title}
        title={title}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          setPlace({ visibility: 'hidden' });
          setCustom(color);
          setOpen(!open);
        }}
      >
        <span className="color-swatch" style={{ background: color }} />
      </button>
      {open &&
        createPortal(
          <>
            <div className="choice-dismiss" onMouseDown={shut} />
            <div className="color-popover" role="dialog" aria-label={title} ref={panel} style={place}>
              <div className="color-palette" role="radiogroup" aria-label={title}>
                {PALETTE.map((hue) => (
                  <div key={hue[0]} className="color-column">
                    {hue.map((swatch) => (
                      <button
                        key={swatch}
                        type="button"
                        role="radio"
                        aria-checked={swatch === color.toLowerCase()}
                        aria-label={swatch}
                        title={swatch}
                        className="color-choice"
                        style={{ background: swatch }}
                        onClick={() => choose(swatch)}
                      />
                    ))}
                  </div>
                ))}
              </div>
              <form
                className="color-custom"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (isValid) choose(custom.trim().startsWith('#') ? custom.trim() : '#' + custom.trim());
                }}
              >
                <label>
                  <span>{customLabel}</span>
                  <input
                    value={custom}
                    spellCheck={false}
                    autoComplete="off"
                    aria-invalid={!isValid || undefined}
                    onChange={(event) => setCustom(event.target.value)}
                  />
                </label>
                <span className="color-swatch" style={{ background: isValid ? custom.trim().replace(/^#?/, '#') : 'transparent' }} />
              </form>
            </div>
          </>,
          document.body,
        )}
    </div>
  );
}
