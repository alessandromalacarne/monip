import { describe, expect, it } from 'vitest';
import {
  appendDigit,
  backspaceDigit,
  MAX_DIGIT_ENTRY_CENTS,
} from './digitEntry';

describe('appendDigit', () => {
  it('shifts typed digits into cents (1250 -> R$ 12,50)', () => {
    let cents = 0;
    for (const digit of [1, 2, 5, 0]) cents = appendDigit(cents, digit);
    expect(cents).toBe(1250);
  });

  it('keeps leading zeros harmless', () => {
    expect(appendDigit(appendDigit(0, 0), 5)).toBe(5);
  });

  it('ignores digits outside 0-9', () => {
    expect(appendDigit(1250, -1)).toBe(1250);
    expect(appendDigit(1250, 10)).toBe(1250);
    expect(appendDigit(1250, 1.5)).toBe(1250);
  });

  it('stops at the maximum entry amount instead of overflowing', () => {
    expect(appendDigit(MAX_DIGIT_ENTRY_CENTS, 9)).toBe(MAX_DIGIT_ENTRY_CENTS);
  });
});

describe('backspaceDigit', () => {
  it('drops the last digit', () => {
    expect(backspaceDigit(1250)).toBe(125);
    expect(backspaceDigit(1)).toBe(0);
  });

  it('never goes below zero', () => {
    expect(backspaceDigit(0)).toBe(0);
  });
});
