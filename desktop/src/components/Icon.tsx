import type { ReactNode } from 'react';

import type { AttachmentKindDto } from '../bindings/AttachmentKindDto';
import { SIDEBAR_GLYPHS } from './sidebarGlyphs';

// Small line icons drawn in the style of the GNOME symbolic set.
const PATHS = {
  chevronDown: 'M4 6l4 4 4-4',
  chevronRight: 'M6 4l4 4-4 4',
  chevronLeft: 'M10 4l-4 4 4 4',
  chevronUp: 'M4 10l4-4 4 4',
  star: 'M8 2l1.8 3.9 4.2.4-3.2 2.9.9 4.2L8 11.3 4.3 13.4l.9-4.2L2 6.3l4.2-.4z',
  attachment: 'M10.5 5L5.8 9.7a1.4 1.4 0 0 0 2 2l5-5a2.8 2.8 0 0 0-4-4l-5 5a4.2 4.2 0 0 0 6 6l4-4',
  compose: 'M3 13.5h10M4 11l7-7 2 2-7 7H4z',
  mail: 'M4 3.5h8a2 2 0 0 1 2 2v5a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-5a2 2 0 0 1 2 -2zM2.6 4.8L8 9l5.4-4.2',
  contacts: 'M8 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM3 13.5c.5-2.5 2.5-4 5-4s4.5 1.5 5 4',
  add: 'M8 3v10M3 8h10',
  file: 'M9 2.5H5.5A1.5 1.5 0 0 0 4 4v8a1.5 1.5 0 0 0 1.5 1.5h5A1.5 1.5 0 0 0 12 12V5.5zM9 2.5V4a1.5 1.5 0 0 0 1.5 1.5H12',
  download: 'M8 2.5v8M5 7.5l3 3 3-3M3 13.5h10',
  sidebar: 'M4 3h8a2 2 0 0 1 2 2v6a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-6a2 2 0 0 1 2 -2zM6.5 3v10',
  columns: 'M4 3h8a2 2 0 0 1 2 2v6a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-6a2 2 0 0 1 2 -2zM6 3v10M10 3v10',
  search: 'M7 3a4 4 0 1 0 0 8 4 4 0 1 0 0-8zM10 10l3.5 3.5',
  close: 'M4 4l8 8M12 4l-8 8',
  calendar: 'M4.5 3.5h7a2 2 0 0 1 2 2v6a2 2 0 0 1 -2 2h-7a2 2 0 0 1 -2 -2v-6a2 2 0 0 1 2 -2zM2.5 7h11M5.5 2v3M10.5 2v3',
  size: 'M2.5 9.5h11V12a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 12zM2.5 9.5l1.2-4.9a1.5 1.5 0 0 1 1.5-1.1h5.6a1.5 1.5 0 0 1 1.5 1.1l1.2 4.9M11 11.5h.5',
  send: 'M2 7.5l12-5-4 12-2.5-5zM7.5 9.5L14 2.5',
  newWindow: 'M9.5 2.5h4v4M13.5 2.5L8 8M12 9v3a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 12V5.5A1.5 1.5 0 0 1 4 4h3',
  signature: 'M2.5 13.5h11M4 11l1-3 6-6 2 2-6 6z',
  snippet: 'M4.5 2.5h4a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1 -1.5 1.5h-4a1.5 1.5 0 0 1 -1.5 -1.5v-8a1.5 1.5 0 0 1 1.5 -1.5zM5 5.5h3M5 8h3M12.5 2.5L11 7h2.5L12 11.5',
  // The Preferences tabs (GNOME's page icons).
  tools: 'M3 13l5.5-5.5M10.5 2.5a3 3 0 0 0-2.3 4.3L3 12l1 1 5.2-5.2a3 3 0 0 0 4.3-2.3l-1.8 1-1.4-1.4 1-1.8zM3 3l2.5 2.5M2.5 4.5l2-2 2.5 2.5-2 2zM10 10l3 3',
  appearance: 'M4 3h8a2 2 0 0 1 2 2v4.5a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-4.5a2 2 0 0 1 2 -2zM5 13.5h6M6 9.5l3.5-4 1 1-3.5 4z',
  lock: 'M5 7h6a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1 -1.5 1.5h-6a1.5 1.5 0 0 1 -1.5 -1.5v-3.5a1.5 1.5 0 0 1 1.5 -1.5zM5.5 7V5a2.5 2.5 0 0 1 5 0v2M8 9.5V11',
  addressBook: 'M5 2.5h6a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1 -1.5 1.5h-6a1.5 1.5 0 0 1 -1.5 -1.5v-8a1.5 1.5 0 0 1 1.5 -1.5zM2.5 5h2M2.5 8h2M2.5 11h2M9 6.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 1 0 0-3zM10.5 8v1a1 1 0 0 0 1.5-.8',
  // The commands' icons, by the names Rust gives them (`ActionIcon`).
  menu: 'M2.5 4h11M2.5 8h11M2.5 12h11',
  newMessage: 'M7.5 3H4.5a2 2 0 0 0-2 2v6.5a2 2 0 0 0 2 2H11a2 2 0 0 0 2-2v-3M6 10l.5-2.5 6-6 2 2-6 6z',
  reply: 'M6.5 3.5L2.5 7.5l4 4M2.5 7.5H9c3 0 4.5 2 4.5 5',
  replyAll: 'M5 3.5l-3.5 4 3.5 4M8.5 3.5l-3.5 4 3.5 4M5 7.5h5c2.8 0 4.2 2 4.2 5',
  forward: 'M9.5 3.5l4 4-4 4M13.5 7.5H7c-3 0-4.5 2-4.5 5',
  selectAll: 'M4.5 2.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1 -2 2h-7a2 2 0 0 1 -2 -2v-7a2 2 0 0 1 2 -2zM5 8l2 2 4-4',
  mailRead: 'M2.5 7v4.5a2 2 0 0 0 2 2h7a2 2 0 0 0 2-2V7L8 2.5zM2.5 7L8 11l5.5-4',
  unstar: 'M8 2l1.8 3.9 4.2.4-3.2 2.9.9 4.2L8 11.3 4.3 13.4l.9-4.2L2 6.3l4.2-.4zM2.5 2.5l11 11',
  spam: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM8 5v3.5M8 10.5v.5',
  notSpam: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM5.5 8l2 2 3-4',
  newFolder: 'M2 5.5A1.5 1.5 0 0 1 3.5 4h2.3a1.5 1.5 0 0 1 1.1.5l1 1h4.6A1.5 1.5 0 0 1 14 7v5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 12zM8 7.5v4M6 9.5h4',
  edit: 'M3 13.5h10M4 11l7-7 2 2-7 7H4z',
  copy: 'M7 5.5h5a1.5 1.5 0 0 1 1.5 1.5v5a1.5 1.5 0 0 1 -1.5 1.5h-5a1.5 1.5 0 0 1 -1.5 -1.5v-5a1.5 1.5 0 0 1 1.5 -1.5zM10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5',
  rules: 'M2.5 3.5h11L9.5 8.5v5l-3-1.5V8.5z',
  delete: 'M5.5 5.5l5 5M10.5 5.5l-5 5M4.5 2.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1 -2 2h-7a2 2 0 0 1 -2 -2v-7a2 2 0 0 1 2 -2z',
  refresh: 'M13 8a5 5 0 1 1-1.5-3.5M13 2.5v3h-3',
  history: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 1 0 0-11zM8 5v3l2 1.5',
  view: 'M2.5 4h11M2.5 8h11M2.5 12h7',
  settings: 'M8 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M12.6 3.4l-1.4 1.4M4.8 11.2l-1.4 1.4',
  keyboard: 'M3.5 4h9a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-9a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2zM4 6.5h.5M7 6.5h.5M10 6.5h.5M5 9.5h6',
  help: 'M8 2a6 6 0 1 0 0 12A6 6 0 1 0 8 2zM6.2 6.2a1.9 1.9 0 1 1 2.6 1.9c-.6.3-.8.6-.8 1.2M8 11.5v.2',
  about: 'M8 2a6 6 0 1 0 0 12A6 6 0 1 0 8 2zM8 7v4M8 5v.2',
  quit: 'M9.5 2.5h-4a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h4M7 8h7M11.5 5.5L14 8l-2.5 2.5',
  rail: 'M4 3h8a2 2 0 0 1 2 2v6a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-6a2 2 0 0 1 2 -2zM6.5 3v10',
  group: 'M6 3a2 2 0 1 0 0 4 2 2 0 1 0 0-4zM2 13c.4-2 2-3.2 4-3.2s3.6 1.2 4 3.2M11 4.2a1.8 1.8 0 1 1 0 3.6M11.5 9.9c1.6.2 2.6 1.3 3 3.1',
  account: 'M8 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM3 13.5c.5-2.5 2.5-4 5-4s4.5 1.5 5 4',
  check: 'M3.5 8.5l3 3 6-7',
  minus: 'M3.5 8h9',
  clear: 'M5.9 3.5H12A1.5 1.5 0 0 1 13.5 5v6a1.5 1.5 0 0 1-1.5 1.5H5.9a1 1 0 0 1-.8-.4L2 8l3.1-4.1a1 1 0 0 1 .8-.4zM8 6l3 4M11 6l-3 4',
  peek: 'M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6a2 2 0 1 0 0 4 2 2 0 1 0 0-4z',
  // GNOME's view-conceal: the eye, struck through.
  conceal: 'M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6a2 2 0 1 0 0 4 2 2 0 1 0 0-4zM2.5 2.5l11 11',
  // GNOME's "edit-clear": a cross in a circle, for removing a row.
  removeRow: 'M8 2a6 6 0 1 0 0 12 6 6 0 1 0 0-12zM6 6l4 4M10 6l-4 4',
  person: 'M8 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM3 13.5c.5-2.5 2.5-4 5-4s4.5 1.5 5 4',
  // Adwaita's `face-smile-symbolic`, for the reaction button.
  smile: 'M8 2a6 6 0 1 0 0 12A6 6 0 1 0 8 2zM5.8 9.5c.6 1.1 1.3 1.6 2.2 1.6s1.6-.5 2.2-1.6M6 6.2v.8M10 6.2v.8',
  // Adwaita's `dialog-password-symbolic`, for the verification-code box.
  password: 'M5 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM7.5 8h6M11.5 8v2M13.5 8v1.5',
  // Adwaita's `dialog-information-symbolic` as GNOME draws it: a light bulb.
  bulb: 'M8 1.5a4.5 4.5 0 0 0-2.5 8.2v1.8h5V9.7A4.5 4.5 0 0 0 8 1.5zM6 13.5h4',
  // The OpenPGP words' icons (Adwaita's `security-high`, `application-certificate`,
  // `emblem-system`, `folder-open`), drawn as line icons like the rest.
  shield: 'M8 1.8l5 1.7v4c0 3-2.2 5.2-5 6.7-2.8-1.5-5-3.7-5-6.7v-4zM5.8 8l1.7 1.7 3-3.4',
  certificate: 'M8 2a3.2 3.2 0 1 0 0 6.4A3.2 3.2 0 1 0 8 2zM6.2 7.6L5 14l3-1.6 3 1.6-1.2-6.4',
  gears: 'M8 5.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5zM8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1',
  folderOpen: 'M2 12V5.5A1.5 1.5 0 0 1 3.5 4h2.1a1.5 1.5 0 0 1 1.1.5l1 1h3.8A1.5 1.5 0 0 1 13 7v.5M3.2 13.5h8.6a1.5 1.5 0 0 0 1.4-1l1.2-3.6a1 1 0 0 0-1-1.4H5.6a1.5 1.5 0 0 0-1.4 1L2.1 12a1.1 1.1 0 0 0 1.1 1.5z',
} as const;

/** Solid glyphs, filled with the text colour and drawn with the even-odd rule,
 * so the mark inside is a hole. */
const SOLID_PATHS = {
  // Adwaita's `dialog-warning-symbolic`: a rounded triangle with an
  // exclamation mark cut out.
  warning:
    'M7.49 2.46Q8 1.6 8.51 2.46L14.49 12.54Q15 13.4 14 13.4H2Q1 13.4 1.51 12.54ZM7.2 5.6v4h1.6v-4zM8 10.75a.95.95 0 1 0 0 1.9.95.95 0 1 0 0-1.9z',
  // Adwaita's `view-more-symbolic`: three dots, one over the other.
  more: 'M8 2.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM8 6.75a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM8 11.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5z',
  // Adwaita's `list-drag-handle-symbolic`: two columns of three dots.
  dragHandle: 'M5.5 2.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM10.5 2.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM5.5 6.75a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM10.5 6.75a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM5.5 11.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5zM10.5 11.25a1.25 1.25 0 1 0 0 2.5 1.25 1.25 0 1 0 0-2.5z',
} as const;

type SidebarGlyphName = keyof typeof SIDEBAR_GLYPHS;

export type IconName = keyof typeof PATHS | keyof typeof SOLID_PATHS | SidebarGlyphName;

/** Whether `name` is an icon this page draws; an extension names its icons
 * with strings Rust cannot check against this list. */
export function hasIcon(name: string): name is IconName {
  return [PATHS, SOLID_PATHS, SIDEBAR_GLYPHS].some((icons) => Object.hasOwn(icons, name));
}

function isSolid(name: IconName): name is keyof typeof SOLID_PATHS {
  return name in SOLID_PATHS;
}

function isSidebarGlyph(name: IconName): name is SidebarGlyphName {
  return name in SIDEBAR_GLYPHS;
}

export function Icon({ name, filled = false }: { name: IconName; filled?: boolean }) {
  if (isSidebarGlyph(name)) {
    return (
      <svg className="icon" viewBox="0 0 18 18" width="16" height="16" aria-hidden="true" fill="currentColor">
        <path d={SIDEBAR_GLYPHS[name]} fillRule="evenodd" />
      </svg>
    );
  }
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

/** GNOME's file-type glyphs for the reader's attachment tiles
 * (`data/icons/.../alcedo-file-*-symbolic.svg`), filled with the text colour. */
const ATTACHMENT_GLYPHS: Record<AttachmentKindDto, ReactNode> = {
  pdf: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <path d="M5.5 8.2h5a.8.8 0 0 1 .8.8v2.6a.8.8 0 0 1-.8.8h-5a.8.8 0 0 1-.8-.8V9a.8.8 0 0 1 .8-.8z" />
    </>
  ),
  document: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <rect x="5.2" y="7.2" width="5.6" height="1.3" rx="0.6" />
      <rect x="5.2" y="9.4" width="5.6" height="1.1" rx="0.55" />
      <rect x="5.2" y="11.4" width="3.6" height="1.1" rx="0.55" />
    </>
  ),
  spreadsheet: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <path d="M5 7.2h6v5.3H5zM6 8.2v1.2h1.6V8.2zm2.6 0v1.2H10V8.2zM6 10.4v1.1h1.6v-1.1zm2.6 0v1.1H10v-1.1z" fillRule="evenodd" />
    </>
  ),
  presentation: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <rect x="5.2" y="10.0" width="1.4" height="2.5" rx="0.4" />
      <rect x="7.3" y="8.4" width="1.4" height="4.1" rx="0.4" />
      <rect x="9.4" y="6.8" width="1.4" height="5.7" rx="0.4" />
    </>
  ),
  image: (
    <>
      <path d="M3.5 3.6h9a0.9 0.9 0 0 1 0.9 0.9v7a0.9 0.9 0 0 1 -0.9 0.9h-9a0.9 0.9 0 0 1 -0.9 -0.9v-7a0.9 0.9 0 0 1 0.9 -0.9z" opacity="0.22" />
      <path d="M3.2 2h9.6a2.2 2.2 0 0 1 2.2 2.2v7.6a2.2 2.2 0 0 1 -2.2 2.2h-9.6a2.2 2.2 0 0 1 -2.2 -2.2v-7.6a2.2 2.2 0 0 1 2.2 -2.2zM3.5 3.6a0.9 0.9 0 0 0 -0.9 0.9v7a0.9 0.9 0 0 0 0.9 0.9h9a0.9 0.9 0 0 0 0.9 -0.9v-7a0.9 0.9 0 0 0 -0.9 -0.9z" fillRule="evenodd" />
      <path d="M2.6 12.4V11l3.4-3.9 2.7 3 1.6-1.7 3.1 3.1v.9zM9.4 6a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0 -2.6 0z" />
    </>
  ),
  audio: (
    <>
      <circle cx="5" cy="12" r="1.6" opacity="0.22" />
      <circle cx="11.5" cy="10.5" r="1.6" opacity="0.22" />
      <path d="M13.2 1.6a.8.8 0 0 1 .8.8v8.1a2.5 2.5 0 1 1-1.5-2.3V4.4L7.5 5.6V12a2.5 2.5 0 1 1-1.5-2.3V3.8a.8.8 0 0 1 .62-.78l6.4-1.4a.8.8 0 0 1 .18-.02zM5 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2zm6.5-1.5a1 1 0 1 0 0 2a1 1 0 1 0 0-2z" fillRule="evenodd" />
    </>
  ),
  video: (
    <>
      <path d="M3.5 4a.9.9 0 0 0-.9.9v6.2a.9.9 0 0 0 .9.9h9a.9.9 0 0 0 .9-.9V4.9a.9.9 0 0 0-.9-.9z" opacity="0.22" />
      <path d="M3.2 2.5h9.6a2.2 2.2 0 0 1 2.2 2.2v6.6a2.2 2.2 0 0 1-2.2 2.2H3.2A2.2 2.2 0 0 1 1 11.3V4.7a2.2 2.2 0 0 1 2.2-2.2zM3.5 4a.9.9 0 0 0-.9.9v6.2a.9.9 0 0 0 .9.9h9a.9.9 0 0 0 .9-.9V4.9a.9.9 0 0 0-.9-.9z" fillRule="evenodd" />
      <path d="M6.5 5.6v4.8a.4.4 0 0 0 .6.35l3.9-2.4a.4.4 0 0 0 0-.7L7.1 5.25a.4.4 0 0 0-.6.35z" />
    </>
  ),
  archive: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <rect x="5.4" y="3.0" width="1.2" height="1.1" rx="0.2" />
      <rect x="6.6" y="4.1" width="1.2" height="1.1" rx="0.2" />
      <rect x="5.4" y="5.2" width="1.2" height="1.1" rx="0.2" />
      <rect x="6.6" y="6.3" width="1.2" height="1.1" rx="0.2" />
      <path d="M5.9 8h1.4a.8.8 0 0 1 .8.8v2.6a.8.8 0 0 1-.8.8H5.9a.8.8 0 0 1-.8-.8V8.8a.8.8 0 0 1 .8-.8zm.1 1.6v1.6h1.2V9.6z" fillRule="evenodd" />
    </>
  ),
  calendar: (
    <>
      <path d="M2.5 6.5v6.1a.9.9 0 0 0 .9.9h9.2a.9.9 0 0 0 .9-.9V6.5z" opacity="0.22" />
      <path d="M3.2 2.5h9.6A2.2 2.2 0 0 1 15 4.7v8.1a2.2 2.2 0 0 1-2.2 2.2H3.2A2.2 2.2 0 0 1 1 12.8V4.7a2.2 2.2 0 0 1 2.2-2.2zM2.5 6.5v6.1a.9.9 0 0 0 .9.9h9.2a.9.9 0 0 0 .9-.9V6.5z" fillRule="evenodd" />
      <rect x="4.2" y="1" width="1.5" height="3" rx="0.75" />
      <rect x="10.3" y="1" width="1.5" height="3" rx="0.75" />
      <rect x="4.3" y="8" width="2" height="2" rx="0.4" />
      <rect x="7" y="8" width="2" height="2" rx="0.4" />
      <rect x="9.7" y="8" width="2" height="2" rx="0.4" />
      <rect x="4.3" y="10.8" width="2" height="2" rx="0.4" />
      <rect x="7" y="10.8" width="2" height="2" rx="0.4" />
    </>
  ),
  contact: (
    <>
      <path d="M3.5 4a.9.9 0 0 0-.9.9v6.2a.9.9 0 0 0 .9.9h9a.9.9 0 0 0 .9-.9V4.9a.9.9 0 0 0-.9-.9z" opacity="0.22" />
      <path d="M3.2 2.5h9.6a2.2 2.2 0 0 1 2.2 2.2v6.6a2.2 2.2 0 0 1-2.2 2.2H3.2A2.2 2.2 0 0 1 1 11.3V4.7a2.2 2.2 0 0 1 2.2-2.2zM3.5 4a.9.9 0 0 0-.9.9v6.2a.9.9 0 0 0 .9.9h9a.9.9 0 0 0 .9-.9V4.9a.9.9 0 0 0-.9-.9z" fillRule="evenodd" />
      <circle cx="6" cy="6.9" r="1.4" />
      <path d="M3.6 10.9c0-1.3 1.1-2.1 2.4-2.1s2.4.8 2.4 2.1z" />
      <rect x="9.4" y="6.2" width="2.8" height="1.1" rx="0.55" />
      <rect x="9.4" y="8.4" width="2.8" height="1.1" rx="0.55" />
    </>
  ),
  email: (
    <>
      <path d="M3.5 4.5a.9.9 0 0 0-.9.9v5.7a.9.9 0 0 0 .9.9h9a.9.9 0 0 0 .9-.9V5.4a.9.9 0 0 0-.9-.9z" opacity="0.22" />
      <path d="M3.2 3h9.6A2.2 2.2 0 0 1 15 5.2v6.1a2.2 2.2 0 0 1-2.2 2.2H3.2A2.2 2.2 0 0 1 1 11.3V5.2A2.2 2.2 0 0 1 3.2 3zM3.5 4.5a.9.9 0 0 0-.9.9v5.7a.9.9 0 0 0 .9.9h9a.9.9 0 0 0 .9-.9V5.4a.9.9 0 0 0-.9-.9z" fillRule="evenodd" />
      <path d="M3.2 5.6l.8-1.1L8 7.4l4-2.9.8 1.1L8 9.1z" />
    </>
  ),
  key: (
    <>
      <circle cx="5.5" cy="10.5" r="2" opacity="0.22" />
      <path d="M5.5 6.5a4 4 0 0 1 3.7 2.5H15v2.2h-1.3v1.8h-2.1v-1.8H9.2A4 4 0 1 1 5.5 6.5zm0 1.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5z" fillRule="evenodd" />
    </>
  ),
  code: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <path d="M6.5 7.6l.8.8-1.7 1.7 1.7 1.7-.8.8L4 10.1zM9.3 7.6l2.5 2.5-2.5 2.5-.8-.8 1.7-1.7-1.7-1.7z" />
    </>
  ),
  text: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
      <rect x="5.2" y="4.0" width="2.4" height="1.1" rx="0.55" />
      <rect x="5.2" y="7.4" width="5.6" height="1.1" rx="0.55" />
      <rect x="5.2" y="9.4" width="5.6" height="1.1" rx="0.55" />
      <rect x="5.2" y="11.4" width="3.6" height="1.1" rx="0.55" />
    </>
  ),
  generic: (
    <>
      <path d="M4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" opacity="0.22" />
      <path d="M4.5 1H9.8L13.5 4.7V13a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2zM4.5 2.5a.5.5 0 0 0-.5.5v10a.5.5 0 0 0 .5.5h7a.5.5 0 0 0 .5-.5V6H9.5a1 1 0 0 1-1-1V2.5z" fillRule="evenodd" />
    </>
  ),
};

/** The colour GNOME tints each kind's glyph and tile with (`attachment_icon`). */
export const ATTACHMENT_TINTS: Record<AttachmentKindDto, string> = {
  pdf: 'red',
  document: 'blue',
  spreadsheet: 'green',
  presentation: 'orange',
  image: 'teal',
  audio: 'pink',
  video: 'purple',
  archive: 'yellow',
  calendar: 'red',
  contact: 'blue',
  email: 'blue',
  key: 'slate',
  code: 'purple',
  text: 'slate',
  generic: 'slate',
};

/** The glyph of an attachment's file type. */
export function AttachmentGlyph({ kind }: { kind: AttachmentKindDto }) {
  return (
    <svg className="icon" viewBox="0 0 16 16" width="18" height="18" aria-hidden="true" fill="currentColor">
      {ATTACHMENT_GLYPHS[kind]}
    </svg>
  );
}
