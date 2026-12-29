import { getLocale } from './i18n/locale.svelte';
import type { Locale } from './i18n/locale.svelte';

const currencyFormatters = new Map<Locale, Intl.NumberFormat>();
const decimalFormatters = new Map<Locale, Intl.NumberFormat>();

function currencyFormatter(locale: Locale): Intl.NumberFormat {
  let formatter = currencyFormatters.get(locale);
  if (!formatter) {
    formatter = new Intl.NumberFormat(locale, {
      style: 'currency',
      currency: 'BRL',
    });
    currencyFormatters.set(locale, formatter);
  }
  return formatter;
}

function decimalFormatter(locale: Locale): Intl.NumberFormat {
  let formatter = decimalFormatters.get(locale);
  if (!formatter) {
    formatter = new Intl.NumberFormat(locale, {
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    });
    decimalFormatters.set(locale, formatter);
  }
  return formatter;
}

/**
 * Format integer cents as BRL in the active UI locale (or an explicit one),
 * e.g. 123456 -> "R$ 1.234,56" in pt-BR and "BRL 1,234.56" in English.
 */
export function formatCents(
  cents: number,
  locale: Locale = getLocale(),
): string {
  return currencyFormatter(locale).format(cents / 100);
}

/**
 * Render integer cents as a plain decimal input value in the active UI
 * locale (or an explicit one), e.g. -123456 -> "-1.234,56" in pt-BR.
 */
export function centsToDecimalInput(
  cents: number,
  locale: Locale = getLocale(),
): string {
  return decimalFormatter(locale).format(cents / 100);
}

const GROUPED_INTEGER = /^\d{1,3}(\.\d{3})+$/;
const DIGITS = /^\d+$/;
const FRACTION = /^\d{1,2}$/;

type AmountDigits = { intDigits: string; fracDigits: string };

function stripSign(rest: string): { sign: number; digits: string } {
  if (rest.startsWith('-')) return { sign: -1, digits: rest.slice(1) };
  if (rest.startsWith('+')) return { sign: 1, digits: rest.slice(1) };
  return { sign: 1, digits: rest };
}

/** Integer part as plain digits, allowing pt-BR thousands grouping ("1.234" -> "1234"). */
function integerDigits(intPart: string): string | null {
  if (!intPart.includes('.')) {
    return DIGITS.test(intPart) ? intPart : null;
  }
  return GROUPED_INTEGER.test(intPart) ? intPart.replace(/\./g, '') : null;
}

function parseCommaForm(rest: string): AmountDigits | null {
  const parts = rest.split(',');
  if (parts.length !== 2) return null;
  const [intPart, fracPart] = parts;
  if (!FRACTION.test(fracPart)) return null;
  const intDigits = integerDigits(intPart);
  return intDigits === null
    ? null
    : { intDigits, fracDigits: fracPart.padEnd(2, '0') };
}

function parseDotForm(rest: string): AmountDigits | null {
  if (GROUPED_INTEGER.test(rest)) {
    return { intDigits: rest.replace(/\./g, ''), fracDigits: '00' };
  }
  const parts = rest.split('.');
  if (parts.length !== 2) return null;
  const [intPart, fracPart] = parts;
  if (!DIGITS.test(intPart) || !FRACTION.test(fracPart)) return null;
  return { intDigits: intPart, fracDigits: fracPart.padEnd(2, '0') };
}

function parseUnsigned(rest: string): AmountDigits | null {
  if (rest.includes(',')) return parseCommaForm(rest);
  if (rest.includes('.')) return parseDotForm(rest);
  return DIGITS.test(rest) ? { intDigits: rest, fracDigits: '00' } : null;
}

/**
 * Parse a user-typed amount into integer cents, or null when invalid.
 * Accepts pt-BR ("1.234,56", "12,5") and English ("12.50", "12") input
 * regardless of the active locale, with an optional leading sign. More
 * than two decimal places is rejected rather than rounded, so cents
 * stay exact.
 */
export function parseToCents(value: string): number | null {
  const rest = value.trim().replace(/\u00A0/g, '');
  if (!rest) {
    return null;
  }
  const { sign, digits } = stripSign(rest);
  const parsed = digits ? parseUnsigned(digits) : null;
  if (parsed === null) {
    return null;
  }
  const cents =
    sign * (Number(parsed.intDigits) * 100 + Number(parsed.fracDigits));
  if (!Number.isSafeInteger(cents)) {
    return null;
  }
  return cents === 0 ? 0 : cents;
}
