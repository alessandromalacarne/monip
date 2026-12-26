import { describe, expect, it } from 'vitest';
import { centsToDecimalInput, formatCents, parseToCents } from './money';

describe('formatCents', () => {
  it('formats zero', () => {
    expect(formatCents(0, 'pt-BR')).toMatch(/R\$\s0,00/);
  });

  it('formats positive amounts with pt-BR grouping', () => {
    expect(formatCents(123456, 'pt-BR')).toMatch(/R\$\s1\.234,56/);
  });

  it('formats negative amounts', () => {
    expect(formatCents(-123456, 'pt-BR')).toMatch(/^-R\$\s1\.234,56$/);
  });

  it('formats BRL amounts with English grouping', () => {
    expect(formatCents(123456, 'en')).toBe('R$1,234.56');
    expect(formatCents(-123456, 'en')).toBe('-R$1,234.56');
  });
});

describe('parseToCents', () => {
  it.each([
    ['0', 0],
    ['12', 1200],
    ['12,5', 1250],
    ['12,50', 1250],
    ['12.50', 1250],
    ['1.234,56', 123456],
    ['1.234', 123400],
    ['-12,50', -1250],
    [' -0,05 ', -5],
  ])('parses %j to %i cents', (input, expected) => {
    expect(parseToCents(input)).toBe(expected);
  });

  it.each(['', '-', 'abc', '12,345', '1,2,3', '--5', '1.23,45'])(
    'rejects %j',
    (input) => {
      expect(parseToCents(input)).toBeNull();
    },
  );

  it('accepts the largest safe cent amount exactly', () => {
    expect(parseToCents('90071992547409,91')).toBe(Number.MAX_SAFE_INTEGER);
  });

  it.each([
    '90071992547409,92',
    '90071992547409,93',
    '999999999999999999,99',
    '-90071992547409,92',
  ])(
    'rejects %j beyond the safe-integer cent range instead of rounding',
    (input) => {
      expect(parseToCents(input)).toBeNull();
    },
  );
});

describe('centsToDecimalInput', () => {
  it('renders edit-form values without the currency symbol', () => {
    expect(centsToDecimalInput(0, 'pt-BR')).toBe('0,00');
    expect(centsToDecimalInput(-5, 'pt-BR')).toBe('-0,05');
    expect(centsToDecimalInput(123456, 'pt-BR')).toBe('1.234,56');
  });

  it('renders edit-form values with English separators', () => {
    expect(centsToDecimalInput(0, 'en')).toBe('0.00');
    expect(centsToDecimalInput(123456, 'en')).toBe('1,234.56');
  });
});
