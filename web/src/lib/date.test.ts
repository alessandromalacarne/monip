import { describe, expect, it } from 'vitest';
import { formatMonthYear, formatShortDay } from './date';

describe('formatShortDay', () => {
  it('formats an ISO date in English', () => {
    expect(formatShortDay('2026-12-25', 'en')).toBe('Dec 25');
  });

  it('formats an ISO date in pt-BR', () => {
    const formatted = formatShortDay('2026-12-25', 'pt-BR');
    expect(formatted).toContain('25');
    expect(formatted).toContain('dez');
  });
});

describe('formatMonthYear', () => {
  it('formats a YYYY-MM key in English', () => {
    expect(formatMonthYear('2026-12', 'en')).toBe('Dec 2026');
  });

  it('formats a YYYY-MM key in pt-BR', () => {
    const formatted = formatMonthYear('2026-12', 'pt-BR');
    expect(formatted).toContain('2026');
    expect(formatted).toContain('dez');
  });
});
