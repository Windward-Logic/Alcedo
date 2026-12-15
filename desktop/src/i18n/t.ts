// Every piece of visible text goes through t(), so scripts/i18n.py can extract
// it into po/alcedo-desktop/. Rust decides the language once (Snapshot.ui_language)
// and the page never asks the browser; until then, and for any text a catalogue
// lacks, the English source text is shown.
import type { UiLanguage } from '../bindings/UiLanguage';
import de from './catalogues/de.json';
import es from './catalogues/es.json';
import fr from './catalogues/fr.json';
import it from './catalogues/it.json';

type Catalogue = Readonly<Record<string, string>>;

const CATALOGUES: Readonly<Record<UiLanguage, Catalogue>> = { en: {}, de, es, fr, it };

let language: UiLanguage = 'en';

/** Switch the page's text (and date formats) to `next`. Called with each
 * snapshot, before the screen it belongs to is drawn. */
export function setLanguage(next: UiLanguage): void {
  language = next;
}

export function currentLanguage(): UiLanguage {
  return language;
}

function translated(text: string): string {
  // Own keys only: a msgid such as "constructor" must not find Object.prototype.
  const catalogue = CATALOGUES[language];
  return Object.hasOwn(catalogue, text) ? (catalogue[text] as string) : text;
}

/** Fills `{name}` placeholders; a name with no value stays as written. */
export function fillValues(text: string, values?: Record<string, string | number>): string {
  if (!values) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => (name in values ? String(values[name]) : whole));
}

/** Text in the user's language, with `{name}` placeholders filled in. The
 * first argument must be a string literal: the extractor reads it. */
export function t(text: string, values?: Record<string, string | number>): string {
  return fillValues(translated(text), values);
}

/** Marks `text` for translation where it sits in a table or constant, and
 * returns it unchanged. Show it with `translateMarked(...)`, not `t(...)`. */
export function tm(text: string): string {
  return text;
}

/** The translation of text marked with `tm()`, looked up where it is shown. */
export function translateMarked(text: string): string {
  return translated(text);
}
