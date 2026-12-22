const formatter = new Intl.NumberFormat('pt-BR', {
  style: 'currency',
  currency: 'BRL',
});

const decimalFormatter = new Intl.NumberFormat('pt-BR', {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

/** Format integer cents as BRL, e.g. 123456 -> "R$ 1.234,56". */
export function formatCents(cents: number): string {
  return formatter.format(cents / 100);
}

/** Render integer cents as a plain decimal input value, e.g. -123456 -> "-1.234,56". */
export function centsToDecimalInput(cents: number): string {
  return decimalFormatter.format(cents / 100);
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
 * Accepts pt-BR ("1.234,56", "12,5") and plain ("12.50", "12") input,
 * with an optional leading sign. More than two decimal places is
 * rejected rather than rounded, so cents stay exact.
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
