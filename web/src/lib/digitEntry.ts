/** Largest amount the operation screen accepts, in cents (R$ 999.999.999,99). */
export const MAX_DIGIT_ENTRY_CENTS = 99_999_999_999;

/**
 * Append one typed digit to a cents amount, terminal-style: each press
 * shifts the amount left, so typing 1, 2, 5, 0 builds 1250 cents
 * (R$ 12,50). Digits outside 0-9 and presses past the maximum are ignored.
 */
export function appendDigit(cents: number, digit: number): number {
  if (!Number.isInteger(digit) || digit < 0 || digit > 9) return cents;
  const next = cents * 10 + digit;
  return next > MAX_DIGIT_ENTRY_CENTS ? cents : next;
}

/** Remove the last typed digit; the amount never goes below zero. */
export function backspaceDigit(cents: number): number {
  if (cents <= 0) return 0;
  return Math.floor(cents / 10);
}
