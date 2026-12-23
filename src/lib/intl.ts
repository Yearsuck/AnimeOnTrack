// Building an Intl formatter loads its locale data and takes tens of microseconds; formatting with
// one takes well under one. The year heatmap alone prints 365 dates and 365 numbers per render,
// so every formatter is built once and kept.
const numbers = new Map<string, Intl.NumberFormat>();
const dates = new Map<string, Intl.DateTimeFormat>();

function kept<T>(cache: Map<string, T>, locale: string, options: object | undefined, build: () => T): T {
  const key = locale + JSON.stringify(options ?? null);
  let found = cache.get(key);
  if (!found) {
    found = build();
    cache.set(key, found);
  }
  return found;
}

export function numberFormat(locale: string, options?: Intl.NumberFormatOptions): Intl.NumberFormat {
  return kept(numbers, locale, options, () => new Intl.NumberFormat(locale, options));
}

export function dateFormat(locale: string, options?: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  return kept(dates, locale, options, () => new Intl.DateTimeFormat(locale, options));
}

/** A `YYYY-MM-DD` day in the given style, or the text itself when it is not a day. */
export function formatDay(iso: string, locale: string, options: Intl.DateTimeFormatOptions): string {
  const d = new Date(`${iso}T00:00:00`);
  return Number.isNaN(d.getTime()) ? iso : dateFormat(locale, options).format(d);
}
