// Date labels. Rust picks the shape (time today, weekday, date, full date);
// the words come from the app's language (Snapshot.ui_language), never the
// browser's, so they agree with the rest of the text. English uses the system's
// regional format.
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

/** English keeps the system's own regional format (en-GB order, 24 hours), as
 * GNOME does; the other languages use their own tag. */
const localeOf = (language: UiLanguage): string | undefined => (language === 'en' ? undefined : language);

function formatsFor(language: UiLanguage): Formats {
  const known = cache.get(language);
  if (known) return known;
  const locale = localeOf(language);
  const made: Formats = {
    time: new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' }),
    weekday: new Intl.DateTimeFormat(locale, { weekday: 'short' }),
    shortDate: new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric' }),
    fullDate: new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: '2-digit' }),
    fullDateTime: new Intl.DateTimeFormat(locale, {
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
