// Pictures in the composer's body. The editor frame may show images from the
// mail origin only, so the page gives it each picture by the address Rust
// serves it from (`<origin>/cid/<sha256>`). Rust names the same picture
// `alcedo-cid://<sha256>`, as the GNOME app's editor does, and the page
// changes one into the other on the way in and out.

import type { InlineImageDto } from '../bindings/InlineImageDto';

const HELD = /alcedo-cid:\/\/([0-9a-f]{64})/g;

const escapeRegExp = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** The HTML Rust holds, as the editor is given it. */
export function toServed(html: string, mailOrigin: string): string {
  return html.replace(HELD, `${mailOrigin}/cid/$1`);
}

/** The HTML the editor holds, as Rust is given it. */
export function toHeld(html: string, mailOrigin: string): string {
  return html.replace(new RegExp(`${escapeRegExp(mailOrigin)}/cid/([0-9a-f]{64})`, 'g'), 'alcedo-cid://$1');
}

/** What the editor inserts at its caret for `images`. */
export function imagesAsHtml(images: InlineImageDto[], mailOrigin: string): string {
  return images
    .map((image) => `<img src="${mailOrigin}/cid/${image.sha256}" alt="" data-cid="${image.content_id}">`)
    .join('');
}

/** What a Markdown body takes at its caret for `images`: GNOME's link by
 * content id, one picture to a line. */
export function imagesAsMarkdown(images: InlineImageDto[]): string {
  return images.map((image) => `![${image.name.replace(/[[\]\n]/g, '')}](cid:${image.content_id})`).join('\n');
}
