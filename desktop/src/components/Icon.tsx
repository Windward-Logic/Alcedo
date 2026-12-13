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
  chevronLeft: 'M10 4l-4 4 4 4',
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
  send: 'M2 7.5l12-5-4 12-2.5-5zM7.5 9.5L14 2.5',
  newWindow: 'M9 2.5h4.5V7M13.5 2.5L8 8M11 9v4.5H2.5V5H7',
  signature: 'M2.5 13.5h11M4 11l1-3 6-6 2 2-6 6z',
  snippet: 'M3 2.5h7v11H3zM5 5.5h3M5 8h3M12.5 2.5L11 7h2.5L12 11.5',
  // The Preferences tabs (GNOME's page icons).
  tools: 'M3 13l5.5-5.5M10.5 2.5a3 3 0 0 0-2.3 4.3L3 12l1 1 5.2-5.2a3 3 0 0 0 4.3-2.3l-1.8 1-1.4-1.4 1-1.8zM3 3l2.5 2.5M2.5 4.5l2-2 2.5 2.5-2 2zM10 10l3 3',
  appearance: 'M2.5 3.5h11v8h-11zM5 13.5h6M6 9.5l3.5-4 1 1-3.5 4z',
  lock: 'M3.5 7.5h9v6h-9zM5.5 7.5V5a2.5 2.5 0 0 1 5 0v2.5M8 10v1.5',
  addressBook: 'M3.5 2.5h9v11h-9zM2.5 5h2M2.5 8h2M2.5 11h2M9 6.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 1 0 0-3zM10.5 8v1a1 1 0 0 0 1.5-.8',
  // The commands' icons, by the names Rust gives them (`ActionIcon`).
  menu: 'M2.5 4h11M2.5 8h11M2.5 12h11',
  newMessage: 'M7.5 3h-5v10.5H13v-5M6 10l.5-2.5 6-6 2 2-6 6z',
  reply: 'M6.5 3.5L2.5 7.5l4 4M2.5 7.5H9c3 0 4.5 2 4.5 5',
  replyAll: 'M5 3.5l-3.5 4 3.5 4M8.5 3.5l-3.5 4 3.5 4M5 7.5h5c2.8 0 4.2 2 4.2 5',
  forward: 'M9.5 3.5l4 4-4 4M13.5 7.5H7c-3 0-4.5 2-4.5 5',
  selectAll: 'M2.5 2.5h11v11h-11zM5 8l2 2 4-4',
  mailRead: 'M2.5 7v6.5h11V7L8 2.5zM2.5 7L8 11l5.5-4',
  unstar: 'M8 2l1.8 3.9 4.2.4-3.2 2.9.9 4.2L8 11.3 4.3 13.4l.9-4.2L2 6.3l4.2-.4zM2.5 2.5l11 11',
  spam: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM8 5v3.5M8 10.5v.5',
  notSpam: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM5.5 8l2 2 3-4',
  folder: 'M2 4.5h4.5l1.5 1.5h6v7.5H2z',
  newFolder: 'M2 4.5h4.5l1.5 1.5h6v7.5H2zM8 7.5v4M6 9.5h4',
  edit: 'M3 13.5h10M4 11l7-7 2 2-7 7H4z',
  copy: 'M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3',
  rules: 'M2.5 3.5h11L9.5 8.5v5l-3-1.5V8.5z',
  delete: 'M4 4l8 8M12 4l-8 8M2.5 2.5h11v11h-11z',
  refresh: 'M13 8a5 5 0 1 1-1.5-3.5M13 2.5v3h-3',
  history: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM8 5v3l2 1.5',
  view: 'M2.5 4h11M2.5 8h11M2.5 12h7',
  settings: 'M8 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M12.6 3.4l-1.4 1.4M4.8 11.2l-1.4 1.4',
  keyboard: 'M1.5 4h13v8h-13zM4 6.5h.5M7 6.5h.5M10 6.5h.5M5 9.5h6',
  help: 'M8 2a6 6 0 1 0 0 12A6 6 0 1 0 8 2zM6.2 6.2a1.9 1.9 0 1 1 2.6 1.9c-.6.3-.8.6-.8 1.2M8 11.5v.2',
  about: 'M8 2a6 6 0 1 0 0 12A6 6 0 1 0 8 2zM8 7v4M8 5v.2',
  quit: 'M9.5 2.5h-6v11h6M7 8h7M11.5 5.5L14 8l-2.5 2.5',
  rail: 'M2.5 3.5h11v9h-11zM6.5 3.5v9',
  group: 'M6 3a2 2 0 1 0 0 4 2 2 0 1 0 0-4zM2 13c.4-2 2-3.2 4-3.2s3.6 1.2 4 3.2M11 4.2a1.8 1.8 0 1 1 0 3.6M11.5 9.9c1.6.2 2.6 1.3 3 3.1',
  account: 'M8 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM3 13.5c.5-2.5 2.5-4 5-4s4.5 1.5 5 4',
  check: 'M3.5 8.5l3 3 6-7',
  minus: 'M3.5 8h9',
  clear: 'M5.5 3.5h8v9h-8L2 8zM8 6l3 4M11 6l-3 4',
  peek: 'M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6a2 2 0 1 0 0 4 2 2 0 1 0 0-4z',
  // GNOME's view-conceal: the eye, struck through.
  conceal: 'M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6a2 2 0 1 0 0 4 2 2 0 1 0 0-4zM2.5 2.5l11 11',
  // GNOME's "edit-clear": a cross in a circle, for removing a row.
  removeRow: 'M8 2a6 6 0 1 0 0 12 6 6 0 1 0 0-12zM6 6l4 4M10 6l-4 4',
  person: 'M8 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM3 13.5c.5-2.5 2.5-4 5-4s4.5 1.5 5 4',
  // Adwaita's `dialog-information-symbolic` as GNOME draws it: a light bulb.
  bulb: 'M8 1.5a4.5 4.5 0 0 0-2.5 8.2v1.8h5V9.7A4.5 4.5 0 0 0 8 1.5zM6 13.5h4',
} as const;

/** Solid glyphs, filled with the text colour and drawn with the even-odd rule,
 * so the mark inside is a hole. */
const SOLID_PATHS = {
  // Adwaita's `dialog-warning-symbolic`: a rounded triangle with an
  // exclamation mark cut out.
  warning:
    'M7.49 2.46Q8 1.6 8.51 2.46L14.49 12.54Q15 13.4 14 13.4H2Q1 13.4 1.51 12.54ZM7.2 5.6v4h1.6v-4zM8 10.75a.95.95 0 1 0 0 1.9.95.95 0 1 0 0-1.9z',
  // Adwaita's `list-drag-handle-symbolic`: two columns of three dots.
  dragHandle: 'M5.5 2.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM10.5 2.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM5.5 6.75a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM10.5 6.75a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM5.5 11.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM10.5 11.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5z',
} as const;

export type IconName = keyof typeof PATHS | keyof typeof SOLID_PATHS;

function isSolid(name: IconName): name is keyof typeof SOLID_PATHS {
  return name in SOLID_PATHS;
}

export function Icon({ name, filled = false }: { name: IconName; filled?: boolean }) {
  if (isSolid(name)) {
    return (
      <svg className="icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" fill="currentColor">
        <path d={SOLID_PATHS[name]} fillRule="evenodd" />
      </svg>
    );
  }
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
