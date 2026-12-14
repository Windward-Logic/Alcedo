// Date labels. Rust picks the shape (time today, weekday, date, full date);
// the words come from the app's language (Snapshot.ui_language), never the
// browser's, so they agree with the rest of the text.
import type { DateDto } from '../bindings/DateDto';
import type { UiLanguage } from '../bindings/UiLanguage';
import { currentLanguage } from '../i18n/t';

interface Formats {
  time: Intl.DateTimeFormat;
  weekday: Intl.DateTimeFormat;
  shortDate: Intl.DateTimeFormat;
  fullDate: Intl.DateTimeFormat;
  fullDateTime: Intl.DateTimeFormat;
}

const cache = new Map<UiLanguage, Formats>();

function formatsFor(language: UiLanguage): Formats {
  const known = cache.get(language);
  if (known) return known;
  const made: Formats = {
    time: new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit' }),
    weekday: new Intl.DateTimeFormat(language, { weekday: 'short' }),
    shortDate: new Intl.DateTimeFormat(language, { month: 'short', day: 'numeric' }),
    fullDate: new Intl.DateTimeFormat(language, { year: 'numeric', month: 'short', day: '2-digit' }),
    fullDateTime: new Intl.DateTimeFormat(language, {
      year: 'numeric',
      month: 'short',
      day: '2-digit',
      hour: 'numeric',
      minute: '2-digit',
    }),
  };
  cache.set(language, made);
  return made;
}

/** The list's date column. */
export function rowDateLabel(date: DateDto): string {
  const when = new Date(date.utc_ms);
  const formats = formatsFor(currentLanguage());
  switch (date.kind) {
    case 'time_today':
      return formats.time.format(when);
    case 'weekday':
      return formats.weekday.format(when);
    case 'date':
      return formats.shortDate.format(when);
    case 'full_date':
      return formats.fullDate.format(when);
  }
}

/** The reader header: always the full date and time. */
export function readerDateLabel(date: DateDto): string {
  return formatsFor(currentLanguage()).fullDateTime.format(new Date(date.utc_ms));
}
