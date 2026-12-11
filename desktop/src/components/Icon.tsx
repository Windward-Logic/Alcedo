// Small line icons drawn in the style of the GNOME symbolic set.
const PATHS = {
  inbox: 'M2.5 9.5h3l1 2h3l1-2h3M2.5 9.5l1.5-6h8l1.5 6v4h-11z',
  drafts: 'M3 13.5h10M4 11l7-7 2 2-7 7H4z',
  sent: 'M2 7.5l12-5-4 12-2.5-5zM7.5 9.5L14 2.5',
  archive: 'M2.5 3.5h11v3h-11zM3.5 6.5v7h9v-7M6.5 9h3',
  junk: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM8 5v3.5M8 10.5v.5',
  trash: 'M3 4.5h10M6 4.5V3h4v1.5M4.5 4.5l.5 9h6l.5-9M7 7v4M9 7v4',
  all: 'M2.5 4.5h11v8h-11zM2.5 4.5L8 9l5.5-4.5',
  other: 'M2 4.5h4.5l1.5 1.5h6v7.5H2z',
  everything: 'M8 2.5v7M5 6.5l3 3 3-3M2.5 10v3.5h11V10',
  chevronDown: 'M4 6l4 4 4-4',
  chevronRight: 'M6 4l4 4-4 4',
  chevronUp: 'M4 10l4-4 4 4',
  star: 'M8 2l1.8 3.9 4.2.4-3.2 2.9.9 4.2L8 11.3 4.3 13.4l.9-4.2L2 6.3l4.2-.4z',
  attachment: 'M10.5 5L5.8 9.7a1.4 1.4 0 0 0 2 2l5-5a2.8 2.8 0 0 0-4-4l-5 5a4.2 4.2 0 0 0 6 6l4-4',
  compose: 'M3 13.5h10M4 11l7-7 2 2-7 7H4z',
  mail: 'M2.5 4.5h11v8h-11zM2.5 4.5L8 9l5.5-4.5',
  contacts: 'M8 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM3 13.5c.5-2.5 2.5-4 5-4s4.5 1.5 5 4',
  add: 'M8 3v10M3 8h10',
  file: 'M4 2.5h5l3 3v8H4zM9 2.5v3h3',
  sidebar: 'M2.5 3.5h11v9h-11zM6.5 3.5v9',
  columns: 'M2.5 3.5h11v9h-11zM6.2 3.5v9M9.8 3.5v9',
  search: 'M7 3a4 4 0 1 0 0 8 4 4 0 1 0 0-8zM10 10l3.5 3.5',
  close: 'M4 4l8 8M12 4l-8 8',
  calendar: 'M2.5 4h11v9.5h-11zM2.5 7h11M5.5 2.5v3M10.5 2.5v3',
  size: 'M2.5 9.5h11v4h-11zM2.5 9.5L4 3.5h8l1.5 6M11 11.5h.5',
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name, filled = false }: { name: IconName; filled?: boolean }) {
  return (
    <svg
      className="icon"
      viewBox="0 0 16 16"
      width="16"
      height="16"
      aria-hidden="true"
      fill={filled ? 'currentColor' : 'none'}
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={PATHS[name]} />
    </svg>
  );
}
