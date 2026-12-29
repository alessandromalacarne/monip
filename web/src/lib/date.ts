import { getLocale } from './i18n/locale.svelte';
import type { Locale } from './i18n/locale.svelte';

/** Format a Date as a local YYYY-MM-DD string (no timezone shift). */
export function isoDate(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${date.getFullYear()}-${month}-${day}`;
}

export function todayIso(): string {
  return isoDate(new Date());
}

/** Format a YYYY-MM-DD date as "<month> <day>" in the active locale, e.g. "Dec 25". */
export function formatShortDay(
  iso: string,
  locale: Locale = getLocale(),
): string {
  return new Date(`${iso}T00:00:00`).toLocaleDateString(locale, {
    month: 'short',
    day: 'numeric',
  });
}

/** Format a YYYY-MM month key as "<month> <year>" in the active locale, e.g. "Dec 2026". */
export function formatMonthYear(
  monthKey: string,
  locale: Locale = getLocale(),
): string {
  const year = Number(monthKey.slice(0, 4));
  const month = Number(monthKey.slice(5, 7));
  return new Date(year, month - 1, 1).toLocaleDateString(locale, {
    month: 'short',
    year: 'numeric',
  });
}
