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

/**
 * Parse a user-typed amount into integer cents, or null when invalid.
 * Accepts pt-BR ("1.234,56", "12,5") and plain ("12.50", "12") input,
 * with an optional leading sign. More than two decimal places is
 * rejected rather than rounded, so cents stay exact.
 */
export function parseToCents(value: string): number | null {
  let rest = value.trim().replace(/\u00A0/g, '');
  let sign = 1;
  if (rest.startsWith('-')) {
    sign = -1;
    rest = rest.slice(1);
  } else if (rest.startsWith('+')) {
    rest = rest.slice(1);
  }
  if (!rest) {
    return null;
  }

  let intDigits = '';
  let fracDigits = '00';

  if (rest.includes(',')) {
    const parts = rest.split(',');
    if (parts.length !== 2) return null;
    const [intPart, fracPart] = parts;
    if (!/^\d{1,2}$/.test(fracPart)) return null;
    if (intPart.includes('.')) {
      if (!/^\d{1,3}(\.\d{3})+$/.test(intPart)) return null;
      intDigits = intPart.replace(/\./g, '');
    } else {
      if (!/^\d+$/.test(intPart)) return null;
      intDigits = intPart;
    }
    fracDigits = fracPart.padEnd(2, '0');
  } else if (rest.includes('.')) {
    if (/^\d{1,3}(\.\d{3})+$/.test(rest)) {
      intDigits = rest.replace(/\./g, '');
    } else {
      const parts = rest.split('.');
      if (
        parts.length !== 2 ||
        !/^\d+$/.test(parts[0]) ||
        !/^\d{1,2}$/.test(parts[1])
      ) {
        return null;
      }
      intDigits = parts[0];
      fracDigits = parts[1].padEnd(2, '0');
    }
  } else {
    if (!/^\d+$/.test(rest)) return null;
    intDigits = rest;
  }

  const cents = sign * (Number(intDigits) * 100 + Number(fracDigits));
  if (!Number.isSafeInteger(cents)) {
    return null;
  }
  return cents === 0 ? 0 : cents;
}
