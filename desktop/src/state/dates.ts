// Date labels. Rust picks the shape (time today, weekday, date, full date);
// the words come from the user's locale here.
import type { DateDto } from '../bindings/DateDto';

const time = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
const weekday = new Intl.DateTimeFormat(undefined, { weekday: 'short' });
const shortDate = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' });
const fullDate = new Intl.DateTimeFormat(undefined, {
  year: 'numeric',
  month: 'short',
  day: '2-digit',
});
const fullDateTime = new Intl.DateTimeFormat(undefined, {
  year: 'numeric',
  month: 'short',
  day: '2-digit',
  hour: 'numeric',
  minute: '2-digit',
});

/** The list's date column. */
export function rowDateLabel(date: DateDto): string {
  const when = new Date(date.utc_ms);
  switch (date.kind) {
    case 'time_today':
      return time.format(when);
    case 'weekday':
      return weekday.format(when);
    case 'date':
      return shortDate.format(when);
    case 'full_date':
      return fullDate.format(when);
  }
}

/** The reader header: always the full date and time. */
export function readerDateLabel(date: DateDto): string {
  return fullDateTime.format(new Date(date.utc_ms));
}
