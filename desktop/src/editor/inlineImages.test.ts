import { describe, expect, it } from 'vitest';

import { imagesAsHtml, imagesAsMarkdown, toHeld, toServed } from './inlineImages';

const ORIGIN = 'alcedo-mail://localhost';
const SHA = 'a'.repeat(64);
const image = { content_id: `${SHA}@alcedo.mail`, name: 'photo [1].png', sha256: SHA };

describe('pictures in the body', () => {
  it('are given to the editor by the address Rust serves them from, and taken back as Rust names them', () => {
    const held = `<p>hi</p><img src="alcedo-cid://${SHA}" data-cid="x@alcedo.mail">`;
    const served = toServed(held, ORIGIN);
    expect(served).toBe(`<p>hi</p><img src="${ORIGIN}/cid/${SHA}" data-cid="x@alcedo.mail">`);
    expect(toHeld(served, ORIGIN)).toBe(held);
  });

  it('leave other images and other addresses alone', () => {
    const html = `<img src="https://example.com/cid/${SHA}"><img src="alcedo-cid://short"><img src="${ORIGIN}/cid/../x">`;
    expect(toServed(html, ORIGIN)).toBe(html);
    expect(toHeld(html, ORIGIN)).toBe(html);
  });

  it('are inserted as images by address, with the content id the body names them by', () => {
    expect(imagesAsHtml([image], ORIGIN)).toBe(`<img src="${ORIGIN}/cid/${SHA}" alt="" data-cid="${SHA}@alcedo.mail">`);
  });

  it('are inserted in Markdown as GNOME does, one to a line, with the name made safe', () => {
    expect(imagesAsMarkdown([image, { ...image, name: 'b.png' }])).toBe(
      `![photo 1.png](cid:${SHA}@alcedo.mail)\n![b.png](cid:${SHA}@alcedo.mail)`,
    );
  });
});
