// Every piece of visible text goes through t(), so Phase 8 can extract the
// strings for translators. English only for now.

/** Text in the user's language, with `{name}` placeholders filled in. */
export function t(text: string, values?: Record<string, string | number>): string {
  if (!values) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in values ? String(values[name]) : whole,
  );
}
